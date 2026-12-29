"""Frozen, client-side CI cases and graders independent of any engine build."""

import json
import math
import time

import mac16_delta_cases as delta
from agent_32k_cases import (
    MIN_INPUT,
    RESERVE,
    WINDOW,
    apply,
    fingerprint,
    fixture,
    payload,
)
from check_agent_32k import require

COLD_LIMIT_S = 44.0


def merge_calls(parts):
    """Assemble indexed argument deltas without altering the model's JSON."""
    calls = []
    for part in parts:
        fn = part["function"]
        if part.get("id"):
            calls.append(dict(part, function=dict(fn)))
        else:
            require(
                len(calls) == 1 and not fn.get("name"), "Unbound tool fragment"
            )
            calls[0]["function"]["arguments"] = (
                calls[0]["function"].get("arguments", "") + fn["arguments"]
            )
    return calls


def primer():
    """Use a separate owner, no tools and no scored archive or task content."""
    prompt = "Here is a color list." + " red blue green yellow" * 6950
    prompt += "\nEnd of list. Reply only with the word READY."
    body = payload("primer", [dict(role="user", content=prompt)], [])
    del body["tools"]
    return body


def validate_primer(data):
    """A server's first model request cannot count as steady-state latency."""
    row = data["primer"]
    require(
        row["input_sha256"] == fingerprint(primer())
        and row["reserve"] == RESERVE
        and row["done"] is True
        and row["finish"] == "stop"
        and row["text"].strip()
        and not row["parts"]
        and row["cached"] == 0
        and MIN_INPUT <= row["prompt"] <= WINDOW - RESERVE
        and row["output"] > 0
        and 0 < row["prefill_s"] <= row["wall_s"] < 600
        and 0
        < data["primer_finished"]
        <= data["cold"][0]["request_started"]
        < data["cold"][1]["request_started"]
        and all(
            c["calls"][0]["input_sha256"] != row["input_sha256"]
            and c["calls"][0]["cached"] == 0
            for c in data["cold"]
        ),
        "Warmup or zero-hit evidence missing",
    )


def warm(case, *, tag):
    """Replay the conversation and independently bind each turn to its request."""
    kind = case["kind"]
    cut, length = delta.bounds(kind, tag)
    messages, tools = delta.initial(kind, cut)
    require(case["passed"] is True and "error" not in case, "Failed warm case")
    available = 0
    for step, row in zip(
        ("action", "receipt", "delta"), case["calls"], strict=True
    ):
        body = dict(payload(kind, messages, tools), user="increment-" + kind)
        require(
            row["step"] == step
            and row["input_sha256"] == fingerprint(body)
            and row["done"] is True
            and row["reserve"] == RESERVE
            and type(row["prompt"]) is int
            and MIN_INPUT <= row["prompt"] <= WINDOW - RESERVE
            and type(row["output"]) is int
            and 0 < row["output"] <= RESERVE
            and type(row["cached"]) is int
            and 0 <= row["cached"] <= available
            and row["cached"] < row["prompt"]
            and math.isfinite(row["wall_s"])
            and 0 < row["first_visible_s"] <= row["wall_s"]
            and 0 < row["prefill_s"] <= row["wall_s"]
            and 0 < row["decode_s"] <= row["wall_s"],
            "Changed request, budget, incomplete stream or invalid timing",
        )
        available = row["prompt"] + row["output"]
        text = row["text"]
        if step == "action":
            require(
                row["finish"] == "tool_calls"
                and row["cached"] == 0
                and row["prompt"] == 27502,
                "Wrong initial state",
            )
            (call,) = merge_calls(row["parts"])
            fn = call["function"]
            outcome = apply(
                kind,
                fn["name"],
                json.loads(fn["arguments"], object_pairs_hook=delta.unique),
            )
            messages.extend(
                [
                    dict(role="assistant", content=text, tool_calls=[call]),
                    dict(
                        role="tool",
                        tool_call_id=call["id"],
                        name=fn["name"],
                        content=json.dumps(outcome),
                    ),
                ]
            )
        else:
            require(
                row["finish"] == "stop"
                and not row["parts"]
                and row["cached"] >= 27502,
                "Unexpected action or cache miss",
            )
            if step == "receipt":
                require(
                    json.loads(text, object_pairs_hook=delta.unique) == outcome,
                    "Invalid receipt",
                )
                messages.extend(
                    [
                        dict(role="assistant", content=text),
                        dict(
                            role="user", content=delta.update(kind, length)[0]
                        ),
                    ]
                )
            else:
                delta.verify(kind, text, outcome["receipt"])
                require(
                    row["prompt"] - row["cached"] == 1024, "Increment is not 1K"
                )
    return dict(
        prompt=row["prompt"],
        cached=row["cached"],
        new_input=1024,
        output=row["output"],
        wall_s=row["wall_s"],
        prefill_s=row["prefill_s"],
        first_visible_s=row["first_visible_s"],
        output_per_s=row["output"] / row["wall_s"],
        decode_per_s=(row["output"] - 1) / row["decode_s"],
    )


def ask(client, body, row):
    """Measure client wall time, including prefill, until the complete SSE terminator."""
    row["input_sha256"] = fingerprint(body)
    row["reserve"] = body["max_tokens"]
    started = time.perf_counter()
    done = False
    content, calls, usage, stats = "", [], {}, {}
    try:
        with client.stream(
            "POST", "/v1/chat/completions", json=body
        ) as response:
            response.raise_for_status()
            for line in response.iter_lines():
                if not line.startswith("data: "):
                    continue
                if line == "data: [DONE]":
                    done = True
                    break
                chunk = json.loads(line[6:])
                if "error" in chunk:
                    raise ValueError("stream-error")
                if chunk.get("usage"):
                    usage, stats = (
                        chunk["usage"],
                        chunk.get("nanoattention", {}),
                    )
                for choice in chunk.get("choices", []):
                    if choice.get("finish_reason"):
                        row["finish"] = choice["finish_reason"]
                    delta = choice["delta"]
                    if delta.get("content") or delta.get("tool_calls"):
                        row.setdefault(
                            "first_visible_s", time.perf_counter() - started
                        )
                    content += delta.get("content") or ""
                    for part in delta.get("tool_calls", []):
                        calls.append(
                            {k: v for k, v in part.items() if k != "index"}
                        )
    finally:
        row.update(wall_s=time.perf_counter() - started, done=done)
    row.update(
        prompt=usage.get("prompt_tokens", 0),
        output=usage.get("completion_tokens", 0),
        cached=usage.get("prompt_tokens_details", {}).get("cached_tokens", 0),
        prefill_s=stats.get("prefill_seconds"),
        decode_s=stats.get("decode_seconds"),
        proposed=stats.get("speculative_proposed"),
        accepted=stats.get("speculative_accepted"),
    )
    if (
        not done
        or not row["output"]
        or not MIN_INPUT <= row["prompt"] <= WINDOW - RESERVE
    ):
        raise ValueError("missing stream or outside the 32K input band")
    return content.strip(), calls


def run_case(client, case, save_progress):
    """Grade one operation, its receipt and a conversation follow-up."""
    kind = case["kind"]
    messages, tools = fixture(kind)
    for step in ("action", "receipt", "recall"):
        row = dict(step=step)
        case["calls"].append(row)
        text, calls = ask(client, payload(kind, messages, tools), row)
        save_progress()
        if step == "action":
            if len(calls) != 1 or row.get("finish") != "tool_calls":
                raise ValueError("expected exactly one tool call")
            fn = calls[0]["function"]
            row.update(tool=fn["name"], arguments=json.loads(fn["arguments"]))
            outcome = apply(kind, row["tool"], row["arguments"])
            messages.extend(
                [
                    dict(role="assistant", content=text, tool_calls=calls),
                    dict(
                        role="tool",
                        tool_call_id=calls[0]["id"],
                        name=fn["name"],
                        content=json.dumps(outcome),
                    ),
                ]
            )
        else:
            row["answer"] = text[:256]
            if calls or row.get("finish") != "stop":
                raise ValueError("unexpected tool or truncated reply")
            if step == "receipt":
                if json.loads(text) != outcome:
                    raise ValueError("incorrect receipt")
                messages.extend(
                    [
                        dict(role="assistant", content=text),
                        dict(
                            role="user",
                            content="Repeat only the receipt string from the last tool result. No quotes or formatting. Do not call any tool.",
                        ),
                    ]
                )
            elif text != outcome["receipt"]:
                raise ValueError("incorrect recall")
    case["passed"] = True


def continuation(client, case, persist, *, tag):
    """Perform a fresh lookup or edit, verify the receipt, then grade the 1K update."""
    kind = case["kind"]
    cut, length = delta.bounds(kind, tag)
    messages, tools = delta.initial(kind, cut)
    for step in ("action", "receipt", "delta"):
        row = dict(step=step)
        case["calls"].append(row)
        body = payload(kind, messages, tools)
        body["user"] = "increment-" + kind
        text, calls = ask(client, body, row)
        row["text"] = text
        row["parts"] = calls
        persist()
        if step == "action":
            require(
                row["finish"] == "tool_calls" and row["cached"] == 0,
                "Expected cold action",
            )
            (call,) = merge_calls(calls)
            fn = call["function"]
            outcome = apply(
                kind,
                fn["name"],
                json.loads(fn["arguments"], object_pairs_hook=delta.unique),
            )
            messages.extend(
                [
                    dict(role="assistant", content=text, tool_calls=[call]),
                    dict(
                        role="tool",
                        tool_call_id=call["id"],
                        name=fn["name"],
                        content=json.dumps(outcome),
                    ),
                ]
            )
        else:
            require(
                not calls and row["finish"] == "stop",
                "Incomplete or unsolicited action",
            )
            if step == "receipt":
                require(
                    json.loads(text, object_pairs_hook=delta.unique) == outcome,
                    "Wrong receipt",
                )
                messages.extend(
                    [
                        dict(role="assistant", content=text),
                        dict(
                            role="user", content=delta.update(kind, length)[0]
                        ),
                    ]
                )
            else:
                delta.verify(kind, text, outcome["receipt"])
                require(
                    row["prompt"] - row["cached"] == 1024, "Wrong increment"
                )
    case["passed"] = True
