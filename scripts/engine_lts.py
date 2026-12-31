"""Fetch the newest LTS for review or install the approved LTS in a source build."""

import argparse
import hashlib
import json
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))


def review_manifest(path, checksum, tag, archive_sha):
    """Inspect a staged release without extracting or executing any member."""
    from evoninfer import weight_channels
    from evoninfer.engine import lts

    name = lts.archive_name(tag)
    archive = path.parent / name
    if (
        path.name != "weights-manifest.json"
        or path.stat().st_size > weight_channels.LIMIT
    ):
        raise ValueError("Invalid standalone manifest.")
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != checksum:
        raise ValueError("Unexpected manifest digest.")
    prefix = name.removesuffix(".tar.gz") + "/"
    with archive.open("rb") as stream:
        if (
            archive.stat().st_size > lts.LIMIT
            or hashlib.file_digest(stream, "sha256").hexdigest() != archive_sha
        ):
            raise ValueError("Unexpected archive digest.")
        stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r:gz") as package:

            def read(member, limit):
                matches = [m for m in package if m.name == prefix + member]
                if (
                    len(matches) != 1
                    or not matches[0].isfile()
                    or not 0 < matches[0].size <= limit
                ):
                    raise ValueError("Missing or ambiguous release member.")
                return package.extractfile(matches[0]).read()

            if read(path.name, weight_channels.LIMIT) != raw:
                raise ValueError("Standalone and embedded manifests differ.")
            weight_channels.check_engine_manifest(json.loads(raw))
            return hashlib.sha256(read(lts.BINARY, lts.LIMIT)).hexdigest()


def main():
    """Stage a newer archive or install the reviewed build input."""
    from evoninfer.engine import lts

    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument(
        "--review-manifest",
        nargs=4,
        metavar=("PATH", "MANIFEST_SHA256", "TAG", "ARCHIVE_SHA256"),
        help="Compare a staged manifest and its adjacent archive with the signed catalog offline.",
    )
    actions.add_argument(
        "--stage-update",
        action="store_true",
        help="Download only. Never change the active engine.",
    )
    args = parser.parse_args()
    build = ROOT / ".build"
    cache = build / "max"
    if args.review_manifest:
        path, *identities = args.review_manifest
        binary_sha = review_manifest(Path(path), *identities)
        print(
            f"Weight identities match. Candidate executable SHA-256 {binary_sha}"
        )
        return
    if args.stage_update:
        candidate = lts.discover()
        print(
            lts.download(cache, *candidate)
            if candidate
            else f"No newer LTS than {lts.TAG}."
        )
        return
    for name, data in lts.approved_files(cache).items():
        directory = build / "evonmaxinfer"
        directory.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=directory) as tmp:
            path = Path(tmp) / name
            path.write_bytes(data)
            path.chmod(0o755 if name == lts.BINARY else 0o644)
            path.replace(directory / name)
    print(f"Verified {lts.TAG} ({lts.REVISION})")


if __name__ == "__main__":
    main()
