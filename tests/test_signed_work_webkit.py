"""Check that the Work clock excludes status messages and failed turns."""

import pytest
from signed_work_webkit import verify


def observation():
    row = dict(
        task=1,
        cache_delta=8332,
        view=dict(
            samples=[[0.02, ["Loading"]], [0.9, ["光的"]]], complete_s=2.1
        ),
        requests=[dict(tool_count=40, status=200, finish="stop")],
    )
    entries = [
        dict(
            type="assistant/message",
            data=dict(
                message=dict(
                    content=[dict(type="text", text="光的散射使天空呈蓝色")]
                )
            ),
        ),
        dict(type="turn/end", data=dict(reason=dict(kind="completed"))),
    ]
    return row, entries


def test_visible_sample_requires_saved_answer():
    row, entries = observation()
    verify(row, entries)
    assert row["first_visible_s"] == 0.9 and row["passed"]


@pytest.mark.parametrize(
    "reason",
    ["miss", "slow", "incorrect", "status", "truncated", "wrong_catalog"],
)
def test_work_failures_stay_failed(reason):
    row, entries = observation()
    if reason == "miss":
        row["cache_delta"] = 0
    if reason == "slow":
        row["view"]["samples"][1][0] = 2.0
    if reason == "incorrect":
        entries[0]["data"]["message"]["content"][0]["text"] = "光的颜色"
    if reason == "status":
        row["view"]["samples"].pop()
    if reason == "truncated":
        row["requests"][0]["finish"] = "length"
    if reason == "wrong_catalog":
        row["requests"][0]["tool_count"] = 39
    verify(row, entries)
    assert not row["passed"]


def test_unexpected_tool_action():
    row, entries = observation()
    entries.insert(0, dict(type="tool/call"))
    with pytest.raises(ValueError):
        verify(row, entries)


@pytest.mark.parametrize(
    "task,text", [(2, "河流带来盐分。"), (3, "Ice is less dense than water.")]
)
def test_additional_explanations(task, text):
    row, entries = observation()
    row["task"] = task
    row["view"]["samples"][1][1] = [text]
    verify(row, entries)
    assert not row["passed"]
    entries[0]["data"]["message"]["content"][0]["text"] = text
    verify(row, entries)
    assert row["passed"]
    entries[0]["data"]["message"]["content"][0]["text"] = text + "</think>"
    verify(row, entries)
    assert not row["passed"]
