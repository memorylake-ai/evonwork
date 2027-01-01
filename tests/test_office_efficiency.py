"""Check native Work timing and repeat classification without launching a Mac app."""

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(
    0, str(Path(__file__).resolve().parents[1] / "examples/work-business")
)
from efficiency import measure, summarize  # noqa: E402


def events():
    def event(kind, seq, at, step=1, **data):
        return dict(
            type=kind, seq=seq, time=at, data=dict(turn=1, step=step, **data)
        )

    def result(seq, at, source, failed):
        return dict(
            event(
                "tool/result",
                seq,
                at,
                message={"toolCallId": str(source), "isError": failed},
            ),
            sourceEventSeqs=[source],
        )

    return [
        event("step/start", 1, 0),
        event("assistant/message", 2, 100),
        event(
            "tool/call",
            3,
            110,
            name="read",
            callId="3",
            arguments='{"path":"private","n":1}',
        ),
        event(
            "tool/call",
            4,
            135,
            name="read",
            callId="4",
            arguments='{"n":1, "path":"private"}',
        ),
        result(5, 150, 4, True),
        result(6, 175, 3, False),
        event("step/start", 7, 180, 2),
        event("assistant/message", 8, 300, 2),
    ]


def test_overlapping_calls_count_once_and_repeats_do_not_leak_arguments():
    row = dict(requests=[{"total_ms": 90}, {"total_ms": 110}])
    stats = measure(events(), row)
    assert stats["tool_wait_s"] == 0.065
    assert stats["between_model_steps_s"] == 0.08
    assert stats["streamed_total_s"] == 0.2
    assert stats["tool_errors"] == 1
    assert stats["repeated_fraction"] == 0.5
    assert "private" not in json.dumps([stats, row])
    steps = events()
    steps[3]["data"]["name"] = "write"
    assert measure(steps, row)["repeated_calls"] == 0


def test_incomplete_or_invalid_timings_fail():
    row = dict(requests=[{"total_ms": 90}, {"total_ms": 110}])
    bad = events()
    bad[4]["data"]["message"]["toolCallId"] = "wrong"
    for records in [bad, events()[:-1], events()[:5] + events()[6:]]:
        with pytest.raises(ValueError):
            measure(records, row)
    for requests in [[], [{"total_ms": 90}, {"total_ms": float("nan")}]]:
        with pytest.raises(ValueError):
            measure(events(), dict(requests=requests))


def test_missing_or_slow_tasks_cannot_improve_success():
    tasks = dict.fromkeys(["a", "b", "c"])
    grades = {"a": {"passed": True}, "b": {"passed": False}}
    row = dict(
        requests=[{"total_ms": 90}, {"total_ms": 110}],
        elapsed_s=90,
        checks={"completion": False},
    )
    row["efficiency"] = measure(events(), row)
    stats = summarize(tasks, {"a": row, "b": {"elapsed_s": 1}}, grades)
    assert stats["delivery_rate"] == 1 / 3
    assert stats["passed_all_checks"] == 0
    assert stats["timed_cases"] == 2
    assert stats["measured_cases"] == 1
    assert stats["elapsed_p95_s"] == 90
    assert stats["elapsed_median_s"] == 45.5
    assert summarize(tasks, {}, {})["repeated_fraction"] is None


def test_setup_count_excludes_using_an_existing_environment():
    row = dict(requests=[{"total_ms": 90}, {"total_ms": 110}])
    records = events()
    for i in (2, 3):
        records[i]["data"].update(
            name="bash",
            arguments=json.dumps(
                {
                    "command": "/usr/bin/python3 -m venv .venv && .venv/bin/pip install openpyxl",
                    "description": str(i),
                }
            ),
        )
    stats = measure(records, row)
    assert stats["setup_calls"] == 2
    assert stats["setup_call_s"] == 0.065
    assert stats["repeated_calls"] == 1
    records[3]["data"]["arguments"] = json.dumps(
        {"command": ".venv/bin/python read.py"}
    )
    stats = measure(records, row)
    assert stats["setup_calls"] == 1
    assert stats["repeated_calls"] == 0
