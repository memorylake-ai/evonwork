"""Run the fixed IQ1 protocol inside a separately verified, mounted Mac app."""

import json
import sys
from pathlib import Path


def main():
    """Use the bundled isolated interpreter, with only the installed test modules."""
    scripts = Path(__file__).resolve().parent
    sys.path[:0] = [str(scripts), str(scripts.parent / "deps")]
    from measure_mac_performance import collect

    engine, image, digest, source, tag, weights, mode = sys.argv[1:]
    if mode not in ("iq1", "iq1-startup", "iq1-tools", "iq1-work"):
        raise ValueError("Unexpected measurement mode")
    output = Path(image).parent / "cases.json"
    record = dict(tag=tag, source=source, sha256=digest)
    if mode == "iq1-tools":
        from signed_cohort import collect_once

        root = Path(weights).parent / "accuracy" / digest
        collect_once(root, record, Path(engine), Path(image), Path(weights))
        print("iq1-tools complete", flush=True)
        return
    try:
        if mode == "iq1-work":
            from signed_work_webkit import collect as work_check

            work_check(record, Path(engine), Path(image), Path(weights), output)
            return
        collect(
            record,
            "m1-pro-16",
            Path(image),
            Path(weights),
            output,
            engine=Path(engine),
            startup_only=mode == "iq1-startup",
        )
    finally:
        if output.is_file():
            print(
                json.dumps(
                    json.loads(output.read_bytes()), separators=(",", ":")
                ),
                flush=True,
            )


if __name__ == "__main__":
    main()
