"""Measure one native Work turn without retaining tool arguments or user text."""

import json
import math
import re
import statistics
from itertools import pairwise

SETUP = re.compile(
    r"(?:^|[\s/;&|])(?:pip(?:3(?:\.\d+)?)?\s+install|uv\s+(?:pip\s+install|add|venv)|"
    r"python(?:3(?:\.\d+)?)?\s+-m\s+venv)\b"
)


def occupied(intervals):
    """Union of call-to-receipt intervals in seconds, including parallel calls once."""
    wait = end = 0
    for start, stop in sorted(intervals):
        wait += max(0, stop - max(start, end))
        end = max(end, stop)
    return wait / 1000


def measure(events, row):
    """Separate serial model steps, inter-step gaps and overlapping tool waits."""
    steps = []
    calls = {}
    tools = []
    results = []
    sequences = set()
    seen = set()
    repeats = 0
    receipts = []
    setup = []
    errors = 0
    for event in events:
        kind = event["type"]
        if kind not in {
            "step/start",
            "assistant/message",
            "tool/call",
            "tool/result",
        }:
            continue
        data = event["data"]
        at = event["time"]
        key = (data["turn"], data["step"])
        if kind == "step/start":
            if steps and (len(steps[-1]) != 3 or steps[-1][2] > at):
                raise ValueError("Missing or overlapping model step")
            steps.append([key, at])
        elif kind == "assistant/message":
            if (
                not steps
                or len(steps[-1]) != 2
                or key != steps[-1][0]
                or at < steps[-1][1]
            ):
                raise ValueError("Unmatched model step")
            steps[-1].append(at)
        elif kind == "tool/call":
            if (
                not steps
                or len(steps[-1]) != 3
                or key != steps[-1][0]
                or at < steps[-1][2]
            ):
                raise ValueError("Tool call outside the current model step")
            args = json.loads(data["arguments"])
            is_setup = data["name"] == "bash" and bool(
                SETUP.search(args.get("command", ""))
            )
            # Display descriptions and timeouts do not change a shell command.
            if data["name"] == "bash":
                args.pop("description", None)
                args.pop("timeoutMs", None)
            action = (data["name"], json.dumps(args, sort_keys=True))
            repeats += action in seen
            seen.add(action)
            seq = event["seq"]
            if seq in sequences or not data["callId"]:
                raise ValueError("Duplicate or missing call identity")
            sequences.add(seq)
            tools.append(dict(name=data["name"], seq=seq, time=at))
            calls[seq] = (key, data["callId"], at, is_setup)
        else:
            (seq,) = event["sourceEventSeqs"]
            message = data["message"]
            call = calls.pop(seq, None)
            if (
                not call
                or seq >= event["seq"]
                or call[:2] != (key, message["toolCallId"])
                or at < call[2]
            ):
                raise ValueError("Invalid tool receipt")
            receipts.append((call[2], at))
            if call[3]:
                setup.append((call[2], at))
            failed = bool(message.get("isError"))
            results.append(dict(seq=seq, time=at, error=failed))
            errors += failed
    if calls or not receipts or not steps or len(steps[-1]) != 3:
        raise ValueError("Incomplete model or tool observations")
    durations = [r["total_ms"] for r in row["requests"]]
    if len(steps) != len(durations) or not all(
        type(d) in (float, int) and math.isfinite(d) and d > 0
        for d in durations
    ):
        raise ValueError("Incomplete stream traces")
    # The next Work step cannot begin before the previous message. This
    # gap includes tools and orchestration, and says nothing about GPU load.
    gap = sum(b[1] - a[2] for a, b in pairwise(steps))
    row.update(tools=tools, receipts=results)
    return dict(
        streamed_requests=len(durations),
        streamed_total_s=sum(durations) / 1000,
        between_model_steps_s=gap / 1000,
        tool_wait_s=occupied(receipts),
        setup_calls=len(setup),
        setup_call_s=occupied(setup),
        tool_calls=len(receipts),
        tool_errors=errors,
        repeated_calls=repeats,
        repeated_fraction=repeats / len(receipts),
    )


def summarize(tasks, turns, grades):
    """Keep missing cases in the denominator and report timing coverage."""
    rows = [turns.get(k, {}) for k in tasks]
    samples = [r["efficiency"] for r in rows if "efficiency" in r]
    elapsed = sorted(r["elapsed_s"] for r in rows if "elapsed_s" in r)
    passed = sum(grades.get(k, {}).get("passed") is True for k in tasks)
    calls = sum(m["tool_calls"] for m in samples)
    repeats = sum(m["repeated_calls"] for m in samples)
    return dict(
        passed_all_checks=sum(
            grades.get(k, {}).get("passed") is True
            and bool(turns.get(k, {}).get("checks"))
            and all(turns[k]["checks"].values())
            and "efficiency" in turns[k]
            and turns[k].get("ttft") != "deferred"
            for k in tasks
        ),
        cases=len(tasks),
        graded_passes=passed,
        delivery_rate=passed / len(tasks),
        timed_cases=len(elapsed),
        measured_cases=len(samples),
        elapsed_median_s=statistics.median(elapsed) if elapsed else None,
        elapsed_p95_s=elapsed[math.ceil(len(elapsed) * 0.95) - 1]
        if elapsed
        else None,
        setup_calls=sum(m["setup_calls"] for m in samples),
        tool_calls=calls,
        tool_errors=sum(m["tool_errors"] for m in samples),
        repeated_calls=repeats,
        repeated_fraction=repeats / calls if calls else None,
        **{
            name: sum(m[name] for m in samples) if samples else None
            for name in (
                "streamed_total_s",
                "between_model_steps_s",
                "tool_wait_s",
                "setup_call_s",
            )
        },
    )
