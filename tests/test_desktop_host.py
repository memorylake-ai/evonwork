"""The native window must receive exactly the verified Rust executable."""

import json
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
HOST = "evoninfer-client-host"


@pytest.fixture
def builder(monkeypatch):
    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    import build_desktop

    return build_desktop


def test_native_mapping_has_no_python_runtime():
    config = ROOT / "desktop/src-tauri/tauri.conf.json"
    resources = json.loads(config.read_bytes())["bundle"]["resources"]
    assert resources == {
        f"resources/{HOST}": HOST,
        "resources/licenses/": "licenses/",
    }


@pytest.mark.parametrize(
    ("distribution", "fail"), [(False, False), (True, False), (False, True)]
)
def test_stage_exact_host_and_clean_environment(
    builder, tmp_path, monkeypatch, distribution, fail
):
    desktop = tmp_path / "desktop"
    resources = desktop / "src-tauri/resources"
    resources.mkdir(parents=True)
    monkeypatch.setattr(builder, "DESKTOP", desktop)
    host = resources / HOST
    host.write_bytes(b"old")
    commands = []

    def run(args, cwd=None):
        commands.append(args)
        if args[0] == "cargo":
            assert cwd == desktop / "core"
            assert "--locked" in args and "--release" in args
            assert ("packaged-updates" in args) is distribution
            output = cwd / "target/release" / HOST
            output.parent.mkdir(parents=True)
            output.write_bytes(b"fresh")
            output.chmod(0o755)
        else:
            assert args[:2] == ["/usr/bin/env", "-i"]
            assert "PATH=" in args and args[-1] == "core-selftest"
            assert Path(args[-2]).read_bytes() == b"fresh"
            assert host.read_bytes() == b"old"
            if fail:
                raise RuntimeError("core check failed")

    if fail:
        with pytest.raises(RuntimeError, match="core check failed"):
            builder.stage_host(resources, run, distribution=distribution)
        assert list(resources.iterdir()) == [host]
        assert host.read_bytes() == b"old"
        return

    expected = builder.stage_host(resources, run, distribution=distribution)
    assert len(commands) == 2
    builder.verify_host(resources, expected)
    assert host.read_bytes() == b"fresh"


@pytest.mark.parametrize(
    "fault", ["missing", "changed", "mode", "link", "legacy"]
)
def test_host_package_rejects_stale_or_missing_bytes(builder, tmp_path, fault):
    host = tmp_path / HOST
    host.write_bytes(b"expected")
    host.chmod(0o755)
    expected = builder.digest(host)
    if fault == "missing":
        host.unlink()
    elif fault == "changed":
        host.write_bytes(b"stale")
    elif fault == "mode":
        host.chmod(0o644)
    elif fault == "link":
        host.rename(tmp_path / "other")
        host.symlink_to("other")
    else:
        (tmp_path / "client-runtime").mkdir()
    with pytest.raises(ValueError):
        builder.verify_host(tmp_path, expected)


def test_capture_uses_native_console_arguments(tmp_path, monkeypatch):
    """Match the macOS child contract when measuring a disposable service."""
    import io
    from unittest.mock import Mock

    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    import capture_mac_release as capture

    connection = capture.Connection("http://127.0.0.1:43210/v1", "x" * 32)
    url, key = connection.credentials()
    monkeypatch.setenv("EVONINFER_API_URL", "http://127.0.0.1:1/v1")
    process = Mock(stdout=io.StringIO('{"launch_url":"fixture"}\n'))
    spawn = Mock(return_value=process)
    monkeypatch.setattr(capture.subprocess, "Popen", spawn)
    engine = tmp_path / "local-engine"
    with capture.console(engine, tmp_path, connection, entry={}) as launch:
        assert launch == "fixture"
        assert spawn.call_args.args[0] == [
            tmp_path / HOST,
            "console",
            "--port",
            "0",
            "--desktop",
        ]
        env = spawn.call_args.kwargs["env"]
        assert env["EVONINFER_API_URL"] == url
        assert env["EVONINFER_API_KEY"] == key
        assert env["EVONINFER_HOME"] == str(tmp_path / ".evoninfer")
    process.terminate.assert_called_once()


def test_desktop_cli_relocates_without_interpreter(
    builder, tmp_path, monkeypatch
):
    """Stage a native fixture and exercise both real packaged paths."""
    import subprocess

    import bundle_setup_engine as setup

    monkeypatch.setattr(setup, "native_files", lambda: {})
    monkeypatch.setattr(setup, "install_runtime", lambda *_: None)
    resources = tmp_path / "Resources"
    resources.mkdir()
    setup.bundle(resources, tmp_path)
    host = resources / HOST
    host.write_bytes(b'#!/bin/sh\nprintf "%s\\n" "$@"\n')
    host.chmod(0o755)
    builder.install_cli(resources, builder.digest(host))
    resources = resources.rename(tmp_path / "Moved App")
    builder.sign_desktop.verify_cli(resources)
    for name in ("evoninfer", "nanoagent"):
        cli = resources / "local-engine" / name
        assert cli.samefile(resources / HOST)
        args = ["serve", "--gguf", "A B", "--no-draft"]
        assert (
            subprocess.check_output(
                [cli, *args], env={"PATH": ""}, text=True
            ).splitlines()
            == args
        )
    (resources / HOST).unlink()
    with pytest.raises(FileNotFoundError):
        subprocess.run([cli, "selftest"], check=True)
    with pytest.raises(ValueError):
        builder.sign_desktop.verify_cli(resources)


@pytest.mark.parametrize(
    "fault",
    [
        "outside",
        "wrong-name",
        "alias",
        "host-link",
        "duplicate",
        "stale",
        "manifest-link",
    ],
)
def test_desktop_cli_manifest_scope(builder, tmp_path, fault):
    signing = builder.sign_desktop
    engine = tmp_path / "local-engine"
    engine.mkdir()
    manifest = engine / "SHA256SUMS"
    manifest.touch()
    host = tmp_path / HOST
    host.write_bytes(b"host")
    host.chmod(0o755)
    builder.install_cli(tmp_path, builder.digest(host))
    cli = engine / "evoninfer"
    other = tmp_path / "other"
    other.write_bytes(host.read_bytes())
    other.chmod(0o755)
    if fault == "outside":
        cli.unlink()
        cli.symlink_to(other)
    elif fault == "alias":
        cli.unlink()
        cli.symlink_to(host)
    elif fault == "wrong-name":
        (engine / "rogue").symlink_to("../" + HOST)
        manifest.write_text(manifest.read_text() + "0" * 64 + "  rogue\n")
    elif fault == "host-link":
        host.unlink()
        host.symlink_to(other)
    elif fault == "manifest-link":
        manifest.symlink_to(manifest.rename(tmp_path / "outside"))
    elif fault == "duplicate":
        manifest.write_text(manifest.read_text() * 2)
    else:
        host.write_bytes(b"modified")
    if fault in ("duplicate", "stale"):
        with pytest.raises(ValueError):
            signing.verify_cli(tmp_path)
    else:
        with pytest.raises(ValueError):
            signing.refresh_engine_manifest(engine)


def test_packaged_cli_rejects_false_startup_success(builder, tmp_path):
    """A launcher returning zero for every command cannot pass acceptance."""
    from check_desktop_runtime import check_cli

    engine = tmp_path / "local-engine"
    engine.mkdir()
    (engine / "SHA256SUMS").touch()
    host = tmp_path / HOST
    host.write_bytes(b"#!/bin/sh\nexit 0\n")
    host.chmod(0o755)
    builder.install_cli(tmp_path, builder.digest(host))
    with pytest.raises(ValueError, match="startup receipt"):
        check_cli(tmp_path, {"HOME": str(tmp_path)}, [])


def test_desktop_only_stages_native_inputs(builder, tmp_path, monkeypatch):
    import bundle_setup_engine as setup

    from evoninfer.engine import lts

    monkeypatch.setattr(
        lts,
        "approved_files",
        lambda _: {lts.BINARY: b"fixture", "LICENSE": b"notice"},
    )
    monkeypatch.setattr(setup, "install_runtime", lambda *_: None)
    setup.bundle(tmp_path, tmp_path)
    engine = tmp_path / "local-engine"
    native = engine / "libexec/evonmaxinfer"
    assert (native / lts.BINARY).stat().st_mode & 0o111
    assert (native / "LICENSE").read_bytes() == b"notice"
    assert lts.sha(native / "weights-catalog.json") == lts.CATALOG_SHA
    assert not (engine / "src").exists()
    assert not list(engine.rglob("*.py"))
    assert not {"uv.lock", "pyproject.toml", "evoninfer", "nanoagent"} & {
        p.name for p in engine.iterdir()
    }
    assert (engine / "LICENSES/Exercism-MIT.txt").is_file()
    assert (engine / "licenses/evonmaxinfer/LICENSE").is_file()


@pytest.mark.parametrize(
    "fault",
    [
        "src",
        "uv.lock",
        "stale.py",
        "python/bad.pth",
        "python/evoninfer.py",
        "python/evoninfer",
        "python/sitecustomize.py",
        "alias",
    ],
)
def test_reject_legacy_extension_layout(builder, tmp_path, fault):
    from check_desktop_runtime import check_extension

    root = tmp_path.resolve()
    bin_dir = root / "python/bin"
    bin_dir.mkdir(parents=True)
    (bin_dir / "python3.12").touch()
    for name in ("python", "python3"):
        (bin_dir / name).symlink_to("python3.12")
    check_extension(root)
    if fault == "alias":
        (bin_dir / "python3").unlink()
        (bin_dir / "python3").symlink_to("/bin/sh")
    else:
        (root / fault).touch()
    with pytest.raises(ValueError, match="extension layout"):
        check_extension(root)


@pytest.mark.parametrize(
    "fault",
    ["release", "manifest", "catalog", "old-engine", "linked", "unlisted"],
)
def test_desktop_lts_rejects_resource_drift(
    builder, tmp_path, monkeypatch, fault
):
    import bundle_setup_engine as setup
    from check_desktop_runtime import check_engine

    from evoninfer import weight_channels
    from evoninfer.engine import lts

    # Substitute only the native archive. Use the real signed catalog and
    # the same release record and resource checks used after staging.
    monkeypatch.setattr(
        lts,
        "approved_files",
        lambda _: {
            lts.BINARY: b"fixture",
            "LICENSE": b"notice",
            "README.md": b"readme",
            lts.MANIFEST: b"{}",
        },
    )
    monkeypatch.setattr(setup, "install_runtime", lambda *_: None)
    setup.bundle(tmp_path, tmp_path / "new-work")
    engine = tmp_path / "local-engine"
    root = engine / "libexec/evonmaxinfer"
    manifest = root / lts.MANIFEST
    catalog = root / "weights-catalog.json"
    record = root / "release.json"
    monkeypatch.setattr(lts, "MANIFEST_SHA", lts.sha(manifest))
    monkeypatch.setattr(
        weight_channels, "check_engine_manifest", lambda _: None
    )
    info = json.loads(record.read_bytes())
    info["manifest_sha256"] = lts.MANIFEST_SHA
    record.write_text(json.dumps(info, sort_keys=True))
    check_engine(engine)
    if fault == "release":
        info["weight_files"][0]["size"] += 1
        record.write_text(json.dumps(info, sort_keys=True))
    elif fault == "manifest":
        manifest.write_text("[]")
    elif fault == "catalog":
        catalog.write_text("{}")
    elif fault == "old-engine":
        (root.parent / "native").mkdir()
    elif fault == "linked":
        catalog.symlink_to(catalog.rename(tmp_path / "other"))
    else:
        (root / "worker").touch()
    with pytest.raises(ValueError, match="LTS"):
        check_engine(engine)
