"""Translate private OpenAI SSE to the public gateway's typed deltas."""

import json
import time

from evoninfer import config, structured
from evoninfer.http import RequestError


def check_single_delta(choice, delta, calls):
    """Refuse extra actions before any tool proposal reaches the caller."""
    parts = delta.get("tool_calls")
    if parts is None:
        parts = []
    if (
        type(choice.get("index", 0)) is not int
        or choice.get("index", 0) != 0
        or choice.get("finish_reason") == "function_call"
        or delta.get("function_call") is not None
        or not isinstance(parts, list)
        or len(parts) > 1
    ):
        raise RequestError(
            "Unexpected tool envelope.", 502, "invalid_tool_call"
        )
    if not parts:
        return
    part = parts[0]
    if (
        not isinstance(part, dict)
        or type(part.get("index")) is not int
        or part["index"] != 0
        or (part.get("id") and calls and calls[0]["id"])
    ):
        raise RequestError(
            "The reader exceeded the single tool call limit.",
            502,
            "unexpected_tool_call",
        )


def collect(response, emit, *, constrained=False, disabled=False, single=False):
    """Deliver committed text and reconstruct OpenAI's indexed tool calls."""
    message = {"role": "assistant", "content": ""}
    started = int(time.time())
    calls = {}
    usage = {}
    finished = None
    metrics = {}
    identifier = created = None
    for line in response:
        if not line.startswith(b"data:"):
            continue
        data = line[5:].strip()
        if data == b"[DONE]":
            if finished is None or identifier is None or not usage:
                break
            prompt = usage.get("prompt_tokens")
            details = usage.get("prompt_tokens_details")
            if type(prompt) is int and isinstance(details, dict):
                cached = details.get("cached_tokens")
                if type(cached) is int and 0 <= cached <= prompt:
                    metrics.update(
                        reused_prefix_tokens=cached,
                        new_prefill_tokens=prompt - cached,
                    )
            if single and calls and finished == "length":
                raise RequestError(
                    "The reader truncated a tool proposal.",
                    502,
                    "truncated_tool_call",
                )
            if single and (bool(calls) != (finished == "tool_calls")):
                raise RequestError(
                    "The reader did not complete a single tool call.",
                    502,
                    "invalid_tool_call",
                )
            if calls:
                message["tool_calls"] = [calls[k] for k in sorted(calls)]
            return dict(
                id=identifier,
                created=created,
                object="chat.completion",
                model=config.MODEL,
                choices=[
                    dict(index=0, message=message, finish_reason=finished)
                ],
                usage=usage,
                nanoattention=metrics,
            )
        chunk = json.loads(data)
        if "error" in chunk:
            raise RequestError(
                str(chunk["error"].get("message", "Engine generation failed."))[
                    :1000
                ],
                502,
            )
        identifier, created = chunk["id"], chunk.get("created", started)
        usage = chunk.get("usage") or usage
        choices = chunk.get("choices", [])
        if constrained:
            structured.verify_chunk(choices, finished)
        if single and (
            not isinstance(choices, list)
            or len(choices) > 1
            or (
                choices
                and (
                    finished is not None
                    or not isinstance(choices[0], dict)
                    or not isinstance(choices[0].get("delta", {}), dict)
                )
            )
        ):
            raise RequestError(
                "Unexpected reader choice.", 502, "invalid_tool_call"
            )
        for choice in choices:
            delta = choice.get("delta", {})
            if single:
                check_single_delta(choice, delta, calls)
            if disabled and (
                delta.get("tool_calls") not in (None, [])
                or delta.get("function_call") is not None
                or choice.get("finish_reason")
                in ("tool_calls", "function_call")
            ):
                raise RequestError(
                    "The reader proposed a tool while dispatch was disabled.",
                    502,
                    "unexpected_tool_call",
                )
            for field in ("content", "reasoning_content"):
                if value := delta.get(field):
                    message[field] = message.get(field, "") + value
                    if emit:
                        emit(field, value)
            for part in delta.get("tool_calls") or []:
                call = calls.setdefault(
                    part["index"],
                    dict(
                        type="function",
                        id="",
                        function={"name": "", "arguments": ""},
                    ),
                )
                if part.get("id"):
                    call["id"] = part["id"]
                for key in ("name", "arguments"):
                    call["function"][key] += (
                        part.get("function", {}).get(key) or ""
                    )
            finished = choice.get("finish_reason") or finished
    raise RequestError("The engine closed before the generation finished.", 502)
