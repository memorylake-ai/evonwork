"""Verify release signing boundaries without requiring a maintainer's credentials."""

import hashlib
import io
import json
import plistlib
import tarfile
from pathlib import Path

import pytest


@pytest.fixture
def signing(monkeypatch):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    import sign_desktop

    return sign_desktop


@pytest.mark.parametrize("fault", [None, "changed", "missing", "mode", "link"])
def test_distribution_requires_reviewed_lts(
    signing, tmp_path, monkeypatch, fault
):
    import build_desktop

    from evoninfer.engine import lts

    monkeypatch.setattr(build_desktop, "ROOT", tmp_path)
    work = tmp_path / ".build/desktop"
    upstream = tmp_path / "reviewed"
    upstream.write_bytes(b"fixture")
    upstream.chmod(0o755)
    monkeypatch.setattr(
        lts, "BINARY_SHA", hashlib.sha256(upstream.read_bytes()).hexdigest()
    )
    runs = []

    def run(command):
        runs.append(command[1].name)
        output = work / "local-engine/libexec/evonmaxinfer" / lts.BINARY
        output.parent.mkdir(parents=True)
        if fault == "link":
            output.symlink_to(upstream)
        elif fault != "missing":
            output.write_bytes(
                b"stale" if fault == "changed" else upstream.read_bytes()
            )
            output.chmod(0o644 if fault == "mode" else 0o755)

    env = {"EVONINFER_BUILD": "/old"}
    if fault:
        with pytest.raises(ValueError, match="differs from the reviewed LTS"):
            build_desktop.bundle_engine(work, env, run, distribution=True)
    else:
        build_desktop.bundle_engine(work, env, run, distribution=True)
    assert runs == ["bundle_setup_engine.py"]


def test_select_one_developer_id_application(signing, monkeypatch):
    first, second = "A" * 40, "B" * 40
    identities = f'  1) {first} "Developer ID Application: Team (123)"\n 2) {second} "Apple Development: Team"\n'
    monkeypatch.setattr(
        signing.subprocess, "check_output", lambda *a, **k: identities
    )
    assert signing.select_identity("auto") == first
    assert signing.select_identity(first.lower()) == first
    with pytest.raises(ValueError):
        signing.select_identity(second)
    identities += f'  3) {second} "Developer ID Application: Team B (222)"\n'
    with pytest.raises(ValueError):
        signing.select_identity("auto")


def test_inside_out_signing_scopes_jit_and_refreshes_updated_binary(
    signing, tmp_path, monkeypatch
):
    app = tmp_path / "EvonWork.app"
    resources = app / "Contents/Resources"
    engine = resources / "local-engine"
    from evoninfer.engine import lts

    native = engine / "libexec/evonmaxinfer" / lts.BINARY
    native.parent.mkdir(parents=True)
    native.write_bytes(bytes.fromhex("cffaedfe") + b"native")
    host = resources / "evoninfer-client-host"
    host.write_bytes(native.read_bytes())
    host.chmod(0o755)
    jit = resources / "harness/bin/node"
    jit.parent.mkdir(parents=True)
    jit.write_bytes(native.read_bytes())
    manifest = engine / "SHA256SUMS"
    manifest.write_text("0" * 64 + f"  {native.relative_to(engine)}\n")
    import build_desktop

    build_desktop.install_cli(resources, build_desktop.digest(host))
    browser = (
        resources
        / "harness/node/node_modules/@evoninfer/work-browser/bin/lightpanda"
    )
    browser.parent.mkdir(parents=True)
    browser.write_bytes(native.read_bytes())
    helper = resources / "harness/node/node_modules/native/Computer Use.app"
    helper.mkdir(parents=True)
    original = helper / "native-helper"
    original.write_bytes(native.read_bytes())
    monkeypatch.setattr(signing, "signed_helper", lambda modules: helper)
    calls = []

    def run(args):
        calls.append(args)
        if args[-1] == host and "--sign" in args:
            host.write_bytes(host.read_bytes() + b"signed-host")
        if args[-1] == native:
            native.write_bytes(native.read_bytes() + b"signed")
        if args[-1] == app and "--sign" in args:
            assert (
                hashlib.sha256(native.read_bytes()).hexdigest()
                in manifest.read_text()
            )

    signing.sign_app(app, "team", tmp_path, run)
    assert native.read_bytes().endswith(b"signed")
    assert host.read_bytes().endswith(b"signed-host")
    signing.verify_cli(resources)
    for name in ("evoninfer", "nanoagent"):
        assert not any(command[-1] == engine / name for command in calls)
        assert f"{build_desktop.digest(host)}  {name}" in manifest.read_text()
    assert any(
        command[-1] == helper and "--sign" in command for command in calls
    )
    assert not any(command[-1] == original for command in calls)
    with_entitlements = [cmd for cmd in calls if "--entitlements" in cmd]
    assert {command[-1] for command in with_entitlements} == {jit, browser}
    assert plistlib.loads(
        (tmp_path / "v8-entitlements.plist").read_bytes()
    ) == {"com.apple.security.cs.allow-jit": True}
    assert calls[-2:] == [
        ["/usr/bin/codesign", "--verify", "--deep", "--strict", app],
        [host, "selftest"],
    ]


def test_rejected_image_cannot_be_stapled_or_released(
    signing, monkeypatch, tmp_path
):
    monkeypatch.setattr(
        signing.subprocess,
        "check_output",
        lambda *a, **k: json.dumps({"status": "Invalid", "id": "submission"}),
    )
    commands = []
    with pytest.raises(ValueError, match="Invalid"):
        signing.notarize(tmp_path / "x.dmg", "team", "profile", commands.append)
    assert len(commands) == 1 and commands[0][0].endswith("codesign")


@pytest.mark.parametrize(
    "entry_name,symlink",
    [("package/../outside", False), ("package/link", True)],
)
def test_locked_work_plugin_extraction_rejects_unsafe_archive_entries(
    signing, tmp_path, monkeypatch, entry_name, symlink
):
    import bundle_work_plugins

    archive = tmp_path / "fixture.tgz"
    with tarfile.open(archive, "w:gz") as tar:
        entry = tarfile.TarInfo(entry_name)
        if symlink:
            entry.type = tarfile.SYMTYPE
            entry.linkname = "../outside"
        else:
            entry.size = 1
        tar.addfile(entry, io.BytesIO(b"x"))
    monkeypatch.setattr(
        bundle_work_plugins, "verified_download", lambda *args: archive
    )
    with pytest.raises(ValueError, match="Unexpected entry"):
        bundle_work_plugins.extract_package(
            tmp_path, "sample", "1", "sha", "package", tmp_path / "stage"
        )
    assert not (tmp_path / "outside").exists()
