"""Fetch the newest LTS for review or install the approved LTS in a source build."""

import argparse
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))


def main():
    """Stage a newer archive or install the reviewed build input."""
    from evoninfer.engine import lts

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--stage-update",
        action="store_true",
        help="Download only. Never change the active engine.",
    )
    args = parser.parse_args()
    build = ROOT / ".build"
    cache = build / "max"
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
