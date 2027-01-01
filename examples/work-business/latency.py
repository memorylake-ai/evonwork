"""Grade observed desktop latency independently from file quality."""

import json
import math
import re


def screen_times(path, answers):
    """First visible answer fragment below the user's Copy control, before the composer."""
    found = {}
    with path.open() as log:
        for line in log:
            at, nodes = json.loads(line)
            after_prompt = False
            for node in nodes:
                if node[0] == "AXButton" and "Copy" in node:
                    after_prompt = True
                if node[0] == "AXTextArea":
                    break
                if not after_prompt or node[0] != "AXStaticText":
                    continue
                fragment = node[3].strip()
                if not fragment or not re.search(r"\w", fragment):
                    continue
                for index, answer in enumerate(answers):
                    if answer.startswith(fragment) or (
                        len(fragment) >= 3 and fragment in answer
                    ):
                        found.setdefault(index, at)
    return found


def observe(row, events, screen, *, include_ttft=True):
    """Use the real answer, never a thought, session title, status or expected answer."""
    turns = [e for e in events if e["type"] == "turn/start"]
    ends = [e for e in events if e["type"] == "turn/end"]
    calls = [e for e in events if e["type"] == "tool/call"]
    answers = []
    for e in events:
        if e["type"] != "assistant/message":
            continue
        content = e["data"]["message"]["content"]
        text = "".join(
            x["text"] for x in content if x["type"] == "text"
        ).strip()
        if text:
            answers.append(text)
    result = dict(row)
    result["completed"] = bool(
        row["completed"]
        and len(turns) == len(ends) == 1
        and ends[0]["data"]["reason"]["kind"] == "completed"
    )
    result["answer"] = answers[-1] if answers and result["completed"] else ""
    if include_ttft:
        observed = screen_times(screen, answers)
        result["first_text_s"] = min(observed.values(), default=None)
        result["final_answer_start_s"] = observed.get(len(answers) - 1)
        result["submit_to_tool_s"] = (
            round((calls[0]["time"] - row["submit_ms"]) / 1000, 3)
            if calls and "submit_ms" in row
            else None
        )
        result["turn_to_tool_s"] = (
            round((calls[0]["time"] - turns[0]["time"]) / 1000, 3)
            if calls and turns
            else None
        )
        result["model_first_event_ms"] = next(
            (r.get("first_event_ms") for r in row["requests"]), None
        )
    else:
        result["final_answer_visible"] = bool(
            result["answer"] and screen_times(screen, [result["answer"]])
        )
    result["tool_errors"] = sum(
        bool(r["error"]) for r in row.get("receipts", [])
    )
    for key in ["input_tokens", "output_tokens"]:
        result[key] = sum(r.get(key, 0) for r in row["requests"])
    return result


def checks(row, file_task):
    """Never let a fast failure, timing omission or successful file mask a failed gate."""

    def within(name, cap):
        value = row.get(name)
        return (
            type(value) in (int, float)
            and math.isfinite(value)
            and 0 <= value <= cap
        )

    limit = 60 if file_task else 15
    return {
        "no_setup": row.get("efficiency", {}).get("setup_calls") == 0,
        # Each Office case starts in a new, isolated home.
        "launch": within("launch_s", 3) and row["launch_s"] > 0,
        "model_event": within("model_first_event_ms", 2000),
        "progress": within("first_text_s", 5) or within("submit_to_tool_s", 5),
        "completion": row.get("completed") is True
        and within("elapsed_s", limit)
        and (
            within("file_seen_s", limit)
            if file_task
            else (
                within("final_answer_start_s", limit)
                or row.get("final_answer_visible") is True
            )
        ),
        "first_attempt": row.get("attempts") == 1
        and row.get("denied_actions") == 0
        and row.get("tool_errors") == 0
        and bool(row.get("tools"))
        and bool(row.get("requests")),
    }
