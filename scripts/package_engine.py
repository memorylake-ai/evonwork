"""Package the native macOS arm64 engine with its locked Python launcher."""

import argparse
import gzip
import hashlib
import io
import json
import platform
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NAME = "evoninfer-engine-0.12.0-macos-arm64"
LAUNCHER = """#!/bin/sh
set -eu
launcher=$0
while [ -L "$launcher" ]; do
    destination=$(readlink "$launcher")
    case $destination in
        /*) launcher=$destination ;;
        *) launcher=$(dirname -- "$launcher")/$destination ;;
    esac
done
root=$(CDPATH= cd -- "$(dirname -- "$launcher")" && pwd -P)
export EVONINFER_BUILD="$root/libexec"
if [ -x "$root/python/bin/python3.12" ]; then
    exec "$root/python/bin/python3.12" -I -B -m evoninfer "$@"
fi
if ! command -v uv >/dev/null 2>&1; then
    echo 'Install uv from https://docs.astral.sh/uv/ and run this command again.' >&2
    exit 2
fi
export PYTHONPYCACHEPREFIX="$root/.bytecode/@SOURCE_FINGERPRINT@"
exec uv run --locked --no-dev --project "$root" evoninfer "$@"
"""


def engine_launcher(files):
    """Isolate bytecode caches across reproducible, same-timestamp package updates."""
    signature = hashlib.sha256()
    for name, data in sorted(files.items()):
        if name.endswith(".py") or name in ("uv.lock", "pyproject.toml"):
            signature.update(
                name.encode() + b"\0" + hashlib.sha256(data).digest()
            )
    return LAUNCHER.replace(
        "@SOURCE_FINGERPRINT@", signature.hexdigest()
    ).encode()


def native_files():
    """Shared audited engine, metadata and notices. No interpreter or launcher."""
    import sys

    sys.path.insert(0, str(ROOT / "src"))
    from evoninfer import weight_channels
    from evoninfer.engine import lts

    # Refuse to build a bundle with an unverified or incompatible model pin.
    shards = weight_channels.release_files()
    runtime = lts.approved_files(ROOT / ".build/max")
    files = {
        name: (ROOT / name).read_bytes()
        for name in (
            "LICENSE",
            "NOTICE",
            "THIRD_PARTY_NOTICES.md",
        )
    }
    for name, data in runtime.items():
        files["libexec/evonmaxinfer/" + name] = data
    files["licenses/evonmaxinfer/LICENSE"] = runtime["LICENSE"]
    files["libexec/evonmaxinfer/release.json"] = json.dumps(
        dict(
            repository=lts.REPO,
            tag=lts.TAG,
            revision=lts.REVISION,
            contract=lts.CONTRACT,
            weights=lts.WEIGHTS,
            weight_files=shards,
            catalog_sha256=lts.CATALOG_SHA,
            manifest_sha256=lts.MANIFEST_SHA,
            archive_sha256=lts.ARCHIVE_SHA,
            upstream_sha256=lts.BINARY_SHA,
        ),
        sort_keys=True,
    ).encode()
    for path in (ROOT / "LICENSES").glob("*.txt"):
        files[path.relative_to(ROOT).as_posix()] = path.read_bytes()
    return files


def package(output):
    """Include Python sources and launchers only in the standalone archive."""
    files = native_files()
    from evoninfer.engine import lts

    for name in ("pyproject.toml", "uv.lock"):
        files[name] = (ROOT / name).read_bytes()
    files["README.md"] = (ROOT / "docs/engine-quickstart.md").read_bytes()
    for directory in ("src/evoninfer", "src/nanoagent"):
        for p in (ROOT / directory).rglob("*"):
            if (
                p.is_file()
                and "vendor" not in p.parts
                and (
                    "engine" not in p.parts
                    or p.name
                    in {
                        "__init__.py",
                        "providers.py",
                        "host.py",
                        "admission.py",
                        "maxinfer.py",
                        "completions.py",
                        "lts.py",
                        "signed_iq1.py",
                    }
                )
                and "__pycache__" not in p.parts
                and p.suffix != ".pyc"
                and not p.name.startswith(".")
            ):
                files[p.relative_to(ROOT).as_posix()] = p.read_bytes()
    files["evoninfer"] = files["nanoagent"] = engine_launcher(files)
    files["START-HERE.txt"] = f"""EvonWork for Apple silicon
Use Server > Model setup to install MemoryLake-Agent-IQ1.
Start the loopback gateway with ./evoninfer serve --gguf PATH/{lts.WEIGHTS} --gguf-release {lts.WEIGHTS}.
Keep the API key private. The bundled engine runs offline after setup.
""".encode()
    checks = "".join(
        hashlib.sha256(data).hexdigest() + "  " + name + "\n"
        for name, data in sorted(files.items())
    )
    files["SHA256SUMS"] = checks.encode()
    output.parent.mkdir(exist_ok=True, parents=True)
    tmp = output.with_suffix(".partial")
    with (
        tmp.open("wb") as raw,
        gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as zipped,
        tarfile.open(fileobj=zipped, mode="w") as archive,
    ):
        for name, data in sorted(files.items()):
            info = tarfile.TarInfo(NAME + "/" + name)
            info.size = len(data)
            info.mode = (
                0o755
                if name
                in (
                    "evoninfer",
                    "nanoagent",
                    "libexec/evonmaxinfer/evonmaxinfer-server",
                )
                else 0o644
            )
            archive.addfile(info, io.BytesIO(data))
    tmp.replace(output)
    output.with_suffix(".gz.sha256").write_text(
        hashlib.sha256(output.read_bytes()).hexdigest()
        + "  "
        + output.name
        + "\n"
    )
    print(f"Built {output.name} with {len(files)} files.")


def main():
    """Build the archive for the supported Apple silicon host."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "--out", type=Path, default=ROOT / "dist" / (NAME + ".tar.gz")
    )
    args = p.parse_args()
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        p.error("Build on the validated macOS arm64 target")
    package(args.out)


if __name__ == "__main__":
    main()
