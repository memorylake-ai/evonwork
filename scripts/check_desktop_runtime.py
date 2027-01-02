"""Exercise the desktop release from a clean home without network access."""

import argparse
import http.client
import json
import os
import re
import signal
import subprocess
import tempfile
import time
from pathlib import Path

from bundle_work_plugins import LIGHTPANDA_VERSION, signed_helper
from sign_desktop import CLI_NAMES, verify_cli

IMPORT_CHECK = """
import sys
from pathlib import Path

import json
import evoninfer
from evoninfer.engine import lts, maxinfer
from evoninfer import weight_channels
root = Path(sys.argv[1]).resolve()
assert Path(sys.prefix).resolve() == root / 'python'
assert Path(evoninfer.__file__).resolve().is_relative_to(root / 'src')
assert all(Path(p).resolve().is_relative_to(root) for p in sys.path)
binary = root / 'libexec/evonmaxinfer' / lts.BINARY
manifest = json.loads((binary.parent / 'release.json').read_bytes())
assert manifest["weight_files"] == weight_channels.release_files()
assert manifest["manifest_sha256"] == lts.MANIFEST_SHA
assert lts.sha(root / "libexec" / "evonmaxinfer" / lts.MANIFEST) == lts.MANIFEST_SHA
assert manifest["catalog_sha256"] == lts.CATALOG_SHA
assert manifest["weights"] == weight_channels.entry(lts.WEIGHTS)["id"]
assert manifest["tag"] == lts.TAG and manifest["revision"] == lts.REVISION
assert manifest["upstream_sha256"] == lts.BINARY_SHA
assert manifest["archive_sha256"] == lts.ARCHIVE_SHA
assert manifest["repository"] == lts.REPO and manifest["contract"] == lts.CONTRACT
assert not any((root / 'libexec' / folder).exists() for folder in ('llama','native','fusion'))
"""


def check_grading(resources, env):
    """Grade real generated scripts. The native host applies its own sandbox."""
    correct = """def transpose(text):
    rows = text.splitlines()
    return '\\n'.join(''.join(row.ljust(i + 1)[i] for row in rows[:1 + max(
        j for j, row in enumerate(rows) if len(row) > i
    )]) for i in range(max(map(len, rows), default=0)))
"""
    marker = Path(env["HOME"]) / "forbidden-grade-write"
    denied = f"""try:
    open({str(marker)!r}, 'w').close()
except PermissionError:
    pass
else:
    raise AssertionError()
"""
    for source, failures in [
        (correct, 0),
        ("def transpose(text): return text", 10),
        (denied + correct, 0),
    ]:
        result = subprocess.run(
            [resources / "local-engine/evoninfer", "grade", "transpose"],
            input=source.encode(),
            cwd=env["HOME"],
            env={**env, "PATH": ""},
            capture_output=True,
            timeout=15,
            check=True,
        )
        receipt = json.loads(result.stdout)
        if (
            marker.exists()
            or receipt["total"] != 12
            or receipt["ran"] != 12
            or receipt["failed"] != failures
            or receipt["skipped"] != 0
            or receipt["passed"] is not (failures == 0)
        ):
            raise ValueError("Unexpected native grading result")


def check_bot_workspace(resources, env):
    """Boot the real web profile with Internet access denied and verify its local login."""
    home = Path(env["HOME"])
    (home / "Documents/deepseek-harness/default-workspace").mkdir(parents=True)
    log = home / "workspace-boot.log"
    policy = (
        "(version 1)(allow default)(deny network*)"
        '(allow network-bind (local ip "localhost:*"))'
        '(allow network-inbound (local ip "localhost:*"))'
        '(allow network-outbound (remote ip "localhost:*"))'
    )
    command = [
        "/usr/bin/sandbox-exec",
        "-p",
        policy,
        resources / "harness/evonbot",
        "--profile",
        "web",
        "--no-open",
        "--host",
        "127.0.0.1",
        "--port",
        "0",
    ]
    with log.open("wb") as output:
        proc = subprocess.Popen(
            command,
            env={**env, "DSH_HOME": str(home / "harness")},
            cwd=home,
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        try:
            deadline = time.monotonic() + 60
            while time.monotonic() < deadline and proc.poll() is None:
                match = re.search(
                    rb"http://127\.0\.0\.1:(\d+)(/\?token=[A-Za-z0-9_%.-]+)",
                    log.read_bytes(),
                )
                if match:
                    conn = http.client.HTTPConnection(
                        "127.0.0.1", int(match[1]), timeout=5
                    )
                    try:
                        conn.request("GET", match[2].decode("ascii"))
                        response = conn.getresponse()
                        if response.status in (
                            200,
                            302,
                            303,
                            307,
                        ) and response.getheader("Set-Cookie"):
                            return
                        raise RuntimeError(
                            "EvonBot did not issue a local session cookie"
                        )
                    finally:
                        conn.close()
                time.sleep(0.15)
            raise RuntimeError(
                "The packaged EvonBot workspace failed to open offline"
            )
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    proc.wait()


def check_search(harness, env, offline):
    """Resolve through Work's actual search plugin and find one disposable file."""
    plugin = (
        harness
        / "node/node_modules/@deepseek-ai/dsh-tool-fs-search/lib/index.js"
    )
    script = (
        "import {execFileSync} from 'node:child_process';"
        "import {realpathSync} from 'node:fs';"
        "const {resolveRgPath} = await import("
        + json.dumps(plugin.as_uri())
        + ");"
        "const rg = await resolveRgPath();"
        "if (realpathSync(rg) !== realpathSync(process.argv[1])) throw Error('Unexpected ripgrep');"
        "const output = execFileSync(rg, ['--no-config', '--files', '--glob', '*.docx'], {encoding:'utf8'});"
        "if (output.trim() !== '复盘.docx') throw Error('Missing Work search result');"
    )
    with tempfile.TemporaryDirectory(dir=env["HOME"]) as folder:
        (Path(folder) / "复盘.docx").touch()
        subprocess.run(
            [
                *offline,
                harness / "bin/node",
                "--input-type=module",
                "-e",
                script,
                harness / "bin/rg",
            ],
            env=env,
            cwd=folder,
            check=True,
            timeout=20,
        )


def check_cli(resources, env, offline):
    """Check the actual collector path without an interpreter or a model."""
    verify_cli(resources)
    for name in CLI_NAMES:
        cmd = [*offline, resources / "local-engine" / name]
        options = dict(cwd=env["HOME"], env={**env, "PATH": ""}, timeout=100)
        subprocess.run([*cmd, "selftest"], check=True, **options)
        # No model path is provided. This must stop at argument validation.
        rejected = subprocess.run(
            [*cmd, "serve"], capture_output=True, **options
        )
        if (
            rejected.returncode != 1
            or rejected.stdout
            or len(rejected.stderr.splitlines()) != 2
            or rejected.stderr.splitlines()[0]
            != b"EVON_GATEWAY_STARTUP=configuration"
        ):
            raise ValueError("Unexpected desktop serve startup receipt")


def check(resources):
    """Run the installed binaries using system utilities and a new home."""
    resources = resources.resolve()
    engine = resources / "local-engine"
    python = engine / "python/bin/python3.12"
    offline = [
        "/usr/bin/sandbox-exec",
        "-p",
        "(version 1)(allow default)(deny network*)",
    ]
    with tempfile.TemporaryDirectory() as home:
        env = dict(
            HOME=home,
            PATH="/usr/bin:/bin",
            TMPDIR=home,
            LC_ALL="C",
            HF_HUB_OFFLINE="1",
            UV_OFFLINE="1",
            HF_HUB_DISABLE_TELEMETRY="1",
        )

        def run(command):
            subprocess.run(command, cwd=home, env=env, check=True, timeout=100)

        run([*offline, resources / "evoninfer-client-host", "selftest"])
        run(
            [
                *offline,
                resources / "harness/evonbot",
                "--version",
            ]
        )
        modules = resources / "harness/node/node_modules"
        helper = signed_helper(modules)
        artwork = (
            Path(__file__).resolve().parents[1]
            / "desktop/src-tauri/icons/icon.icns"
        )
        for root in (resources, helper / "Contents/Resources"):
            if (root / "icon.icns").read_bytes() != artwork.read_bytes():
                raise RuntimeError(
                    f"Packaged Mac icon differs from source in {root}"
                )
        plugin = modules / "@evoninfer/work-browser/index.js"
        actual = subprocess.check_output(
            [*offline, plugin.parent / "bin/lightpanda", "version"],
            env={**env, "LIGHTPANDA_DISABLE_TELEMETRY": "true"},
            cwd=home,
            text=True,
            timeout=20,
        ).strip()
        if actual != LIGHTPANDA_VERSION:
            raise RuntimeError("Unexpected packaged Lightpanda version")
        code = (
            "const {apply} = await import(" + json.dumps(plugin.as_uri()) + ");"
            "const names = []; apply({ on() {}, effect() {}, agentPresets: { composedPreset: id => id }, "
            "tools: { register(t, scope) { if (scope && !scope.when({agent: {ctx: 'evon-essentials'}})) "
            "throw Error('Browser unavailable in ordinary Work'); names.push(t.name); } } });"
            "if (!names.includes('browser_open') || !names.includes('browser_screenshot') || names.length !== 8) process.exit(1);"
        )
        run(
            [
                *offline,
                resources / "harness/bin/node",
                "--input-type=module",
                "-e",
                code,
            ]
        )
        run(
            [
                *offline,
                resources / "harness/bin/node",
                Path(__file__).resolve().with_name("check_work_office.mjs"),
                resources / "harness",
            ]
        )
        run(
            [
                *offline,
                resources / "harness/bin/node",
                Path(__file__).resolve().with_name("index_work_runtime.mjs"),
                resources / "harness",
                "--verify",
            ]
        )
        check_search(resources / "harness", env, offline)
        check_bot_workspace(resources, env)
        reader = engine / "libexec/evonmaxinfer/evonmaxinfer-server"
        if (
            reader.is_symlink()
            or not reader.is_file()
            or not os.access(reader, os.X_OK)
        ):
            raise ValueError("Missing verified EvonMaxInfer LTS executable.")
        run([*offline, "/usr/bin/codesign", "--verify", "--strict", reader])
        check_cli(resources, env, offline)
        run([*offline, python, "-I", "-B", "-c", IMPORT_CHECK, engine])
        check_grading(resources, env)
        if (Path(home) / ".local/share/uv").exists():
            raise RuntimeError(
                "The packaged runtime attempted to provision Python"
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("resources", type=Path)
    check(parser.parse_args().resources)
