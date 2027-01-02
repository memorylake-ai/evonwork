"""Build a self-contained upgrade for the existing evonci forced command."""

import argparse
import base64
import io
import sysconfig
import tarfile
from pathlib import Path

INSTALL = """#!/bin/bash
set -euo pipefail
umask 077
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
cd "$HOME/.ssh"
test "$(id -un)" = evonci
test "$(sysctl -n machdep.cpu.brand_string)" = 'Apple M1 Pro'
test "$(sysctl -n hw.memsize)" = 17179869184
case " $(id -Gn) " in *' admin '*) exit 1;; esac
test -f evonwork-client.sh && test ! -L evonwork-client.sh
grep -q 'restrict,command="/bin/sh ~/.ssh/evonwork-client.sh"' authorized_keys
tmp=$(mktemp -d ./evonwork-install.XXXXXXXX)
trap 'rm -rf "$tmp"' EXIT
base64 -D <<'PAYLOAD' | tar -xzf - -C "$tmp"
"""
END = """PAYLOAD
/bin/sh "$tmp/scripts/mac_client_check.sh" m1-pro-16
if test -e evonwork-live; then mv evonwork-live "$tmp/previous"; fi
mkdir "$tmp/new"
mv "$tmp/scripts" "$tmp/deps" "$tmp/new/"
mv "$tmp/new" evonwork-live
cp -p evonwork-client.sh "$tmp/old"
mv "$tmp/old" evonwork-client.previous
cp evonwork-live/scripts/mac_client_check.sh "$tmp/client"
mv "$tmp/client" evonwork-client.sh
SSH_ORIGINAL_COMMAND=iq1-info /bin/sh evonwork-client.sh
echo "EvonWork IQ1 已启用，原 SSH 用户及密钥不变。"
"""


# The Rust application contains no importable evoninfer package. These
# dependencies belong to the owner-installed test controller only. Never
# add a session, launcher or worker from the installation under test.
CONTROLLER_FILES = (
    "__init__.py",
    "benchmark.py",
    "client.py",
    "code_eval.py",
    "config.py",
    "connection.py",
    "datasets.py",
    "engine/__init__.py",
    "engine/lts.py",
    "evaluation.py",
    "frozen_pack.py",
    "hardware.py",
    "http.py",
    "instance.py",
    "inventory.py",
    "model_files.py",
    "model_transfer.py",
    "setup_runtime.py",
    "store.py",
    "structured.py",
    "weight_channels.py",
    "data/datasets/agent-tools.json",
    "data/mac-hardware.json",
    "data/setup-files.json",
    "data/weights-catalog.json",
    "data/weights-public.pem",
)


def package(path):
    """Include the reviewed test tools, fixtures and pure Python HTTP client."""
    data = io.BytesIO()
    scripts = Path(__file__).resolve().parent
    deps = Path(sysconfig.get_paths()["purelib"])
    with tarfile.open(fileobj=data, mode="w:gz") as archive:
        for file in [
            *scripts.glob("*.py"),
            scripts / "mac_client_check.sh",
            scripts / "m1_inference.sh",
        ]:
            archive.add(file, arcname="scripts/" + file.name)
        for name in CONTROLLER_FILES:
            source = scripts.parent / "src/evoninfer" / name
            if source.is_symlink() or not source.is_file():
                raise ValueError(f"Invalid controller input: {name}")
            archive.add(source, arcname="deps/evoninfer/" + name)
        for name in (
            "anyio",
            "h11",
            "idna",
            "httpx",
            "httpcore",
            "certifi",
            "sniffio",
            "typing_extensions",
        ):
            files = (
                (deps / name).rglob("*")
                if (deps / name).is_dir()
                else [deps / (name + ".py")]
            )
            for file in files:
                if file.suffix in (".py", ".pem"):
                    archive.add(
                        file,
                        arcname="deps/" + file.relative_to(deps).as_posix(),
                    )
            for folder in deps.glob(name + "-*.dist-info/licenses"):
                archive.add(folder, arcname="deps/licenses/" + name)
    path.write_text(
        INSTALL + base64.encodebytes(data.getvalue()).decode() + END
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    package(parser.parse_args().path)
