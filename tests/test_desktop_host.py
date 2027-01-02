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
