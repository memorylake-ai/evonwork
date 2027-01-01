"""Regrade saved Work UI evidence without inferring a tool event from prose."""

import argparse
import hashlib
import json
from pathlib import Path


def answer_time(event):
    """Require a visible answer paragraph that starts the recorded final reply."""
    reply = event["reply"].replace("[release.txt](release.txt)", "release.txt")
    for elapsed, _, paragraphs in event["samples"]:
        for text in paragraphs:
            if text.strip() and (
                reply.startswith(text.strip())
                or event["reply"].startswith(text.strip())
            ):
                return elapsed
    return None


def review(raw):
    """Require fresh, matched reads and follow-ups without repeating a submission."""
    data = json.loads(raw)
    observations = []
    if [r["phase"] for r in data["rows"]] != ["first", "restart"]:
        raise ValueError("Both phases are required")
    for row in data["rows"]:
        if [e["n"] for e in row["events"]] != [1, 2]:
            raise ValueError("Expected two turns")
        for event in row["events"]:
            first = answer_time(event)
            receipt_ok = (
                event["receipt_verified"]
                and row["receipt"] in event["reply"]
                and event["cumulative_calls"] == ["read"]
                and (event["n"] == 1 or event["reply"] == row["receipt"])
            )
            observations.append(
                dict(
                    phase=row["phase"],
                    turn=event["n"],
                    first_answer_s=first,
                    complete_s=event["complete_s"],
                    receipt_verified=receipt_ok,
                    passed=bool(
                        receipt_ok
                        and first is not None
                        and 0 < first < 2
                        and first <= event["complete_s"]
                        and event["requests"]
                        and all(
                            r.get("status") == 200 for r in event["requests"]
                        )
                    ),
                )
            )
    return dict(
        installer=data["installer"],
        raw_sha256=hashlib.sha256(raw).hexdigest(),
        method="Answer paragraphs only. No separate tool event selector was recorded.",
        observations=observations,
        passed=all(o["passed"] for o in observations),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("result", type=Path)
    result = review(parser.parse_args().result.read_bytes())
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result["passed"] else 1)
