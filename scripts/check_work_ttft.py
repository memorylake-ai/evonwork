"""Bind Work's startup inputs to an upstream TTFT review, without recording user data."""

import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RECORD = Path("docs/work-ttft.json")
INPUTS = (
    "src/evoninfer/bot*.py",
    "src/evoninfer/data/work-standard.json",
    "src/evoninfer/work_*.py",
    "src/evoninfer/engine/maxinfer.py",
    "src/evoninfer/engine/lts.py",
    "src/evoninfer/api.py",
    "src/evoninfer/request_options.py",
    "scripts/configure_work_harness.py",
    "scripts/bundle_bot_runtime.py",
    "scripts/index_work_runtime.mjs",
    "scripts/bundle_work_plugins.py",
    "desktop/core/src/work-profile.json",
    "desktop/core/src/work.rs",
    "desktop/core/src/turn.rs",
    "desktop/core/src/upstream.rs",
    "desktop/core/src/memory/mod.rs",
    "desktop/core/src/memory/projection.rs",
    "desktop/work-*.js",
    "desktop/work-browser/**/*",
    "pyproject.toml",
)
PREFIX = "https://github.com/flyinweb/evonmaxinfer/issues/"


def fingerprint(root):
    """Hash stable tracked source paths and content in deterministic order."""
    inputs = {
        p
        for glob in INPUTS
        for p in root.glob(glob)
        if p.is_file() and "node_modules" not in p.parts
    }
    digest = hashlib.sha256()
    for path in sorted(inputs):
        digest.update(path.relative_to(root).as_posix().encode() + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def validate(current, baseline=None):
    """Require a fresh upstream issue when the contract inputs change."""
    issue = current["issue"]
    if not re.fullmatch(re.escape(PREFIX) + r"[1-9][0-9]*", issue):
        raise ValueError("Expected an EvonMaxInfer issue URL.")
    if current["sha256"] != fingerprint(ROOT):
        raise ValueError(
            "Work startup inputs changed. Open an EvonMaxInfer TTFT issue and run scripts/check_work_ttft.py --issue NUMBER."
        )
    if (
        baseline
        and current["sha256"] != baseline["sha256"]
        and issue == baseline["issue"]
    ):
        raise ValueError(
            "A new Work startup contract needs its own EvonMaxInfer issue."
        )


def main():
    """Check the current review or bind it to a newly opened upstream issue."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--issue", type=int)
    parser.add_argument("--base")
    args = parser.parse_args()
    path = ROOT / RECORD
    previous = json.loads(path.read_text()) if path.exists() else None
    if args.issue:
        record = dict(issue=PREFIX + str(args.issue), sha256=fingerprint(ROOT))
        validate(record, previous)
        path.write_text(json.dumps(record, indent=2) + "\n")
    else:
        base = None
        if args.base:
            if not re.fullmatch(r"[0-9a-f]{40}", args.base):
                raise ValueError("Expected a base commit SHA.")
            if subprocess.check_output(
                ["git", "ls-tree", args.base, "--", str(RECORD)], cwd=ROOT
            ):
                base = json.loads(
                    subprocess.check_output(
                        ["git", "show", f"{args.base}:{RECORD}"], cwd=ROOT
                    )
                )
        validate(previous, base)
    print("Work TTFT review verified.")


if __name__ == "__main__":
    main()
