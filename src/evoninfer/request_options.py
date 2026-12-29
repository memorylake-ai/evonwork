"""Validate OpenAI gateway inputs independently of the private inference process."""

import json
import math

MODEL_ID = "flint"
MODEL_ALIASES = frozenset({"flint", "qwen4", "qwen4-35b-a3b"})
EFFORTS = ("xhigh", "high", "low", "off")
DEFAULT_EFFORT = "low"


class AdapterError(ValueError):
    """Describe a malformed public completion request."""

    def __init__(self, message, status=400):
        super().__init__(message)
        self.status = status


def positive(value, name):
    """Bound a token count to a positive integer."""
    if type(value) is not int or not 0 < value <= 0xFFFFFFFF:
        raise AdapterError("{} must be a positive u32".format(name))
    return value


def _validate_image_url(url):
    if not isinstance(url, str):
        raise AdapterError("image url must be a string")
    url = url.strip()
    if not url:
        raise AdapterError("image url must be non-empty")
    lower = url.lower()
    if lower.startswith("data:"):
        comma = url.find(",")
        if comma < 0:
            raise AdapterError("malformed image data URI")
        params = [p.strip().lower() for p in url[5:comma].split(";")]
        if "base64" not in params:
            raise AdapterError("image data URI must be base64-encoded")
        return url
    if "://" in url:
        scheme = lower.split("://", 1)[0]
        if scheme not in ("http", "https", "file"):
            raise AdapterError("unsupported image URL scheme")
        return url
    if ":" in url.split("/", 1)[0]:
        raise AdapterError("unsupported image URL scheme")
    return url


def _normalize_image_part(part):
    detail = part.get("detail", "auto")
    raw_img = part.get("image_url")
    if isinstance(raw_img, dict):
        url = raw_img.get("url")
        detail = raw_img.get("detail", detail)
    elif isinstance(raw_img, str):
        url = raw_img
    elif isinstance(part.get("url"), str):
        url = part["url"]
    elif isinstance(part.get("image"), str):
        url = part["image"]
    else:
        raise AdapterError("invalid image content part")
    if detail is None:
        detail = "auto"
    if detail not in ("auto", "low", "high"):
        raise AdapterError("image detail must be auto, low, or high")
    return dict(
        type="image_url",
        image_url=dict(url=_validate_image_url(url), detail=detail),
    )


def content_text(value):
    """Extract text from a validated content part."""
    if value is None:
        return ""
    if isinstance(value, str):
        return value
    if isinstance(value, list) and all(
        isinstance(v, dict)
        and v.get("type") == "text"
        and isinstance(v.get("text"), str)
        for v in value
    ):
        return "\n".join(v["text"] for v in value)
    raise AdapterError("only text message content is supported")


def normalize_content(value, role, allow_images=False):
    """Check content shape for the supplied role."""
    if not allow_images:
        return content_text(value)
    if value is None:
        return ""
    if isinstance(value, str):
        return value
    if not isinstance(value, list):
        raise AdapterError(
            "message content must be text or an array of content parts"
        )
    parts = []
    has_image = False
    for item in value:
        if isinstance(item, str):
            parts.append(dict(type="text", text=item))
            continue
        if not isinstance(item, dict):
            raise AdapterError("invalid message content part")
        ptype = item.get("type")
        if ptype in ("text", "input_text"):
            text = item.get("text")
            if not isinstance(text, str):
                raise AdapterError(
                    "text content part requires a string text field"
                )
            parts.append(dict(type="text", text=text))
        elif ptype in ("image_url", "input_image", "image"):
            if role not in ("user", "tool"):
                raise AdapterError(
                    "image content is only supported for user and tool messages"
                )
            parts.append(_normalize_image_part(item))
            has_image = True
        else:
            raise AdapterError("unsupported message content part type")
    if not has_image:
        return "\n".join(p["text"] for p in parts)
    return parts


def normalize_messages(messages, allow_images=False):
    """Validate messages and function call arguments."""
    if not isinstance(messages, list) or not 0 < len(messages) <= 4096:
        raise AdapterError("messages must be a nonempty bounded array")
    result = []
    for raw in messages:
        if not isinstance(raw, dict) or raw.get("role") not in (
            "system",
            "developer",
            "user",
            "assistant",
            "tool",
        ):
            raise AdapterError("unsupported message role")
        message = dict(
            role=raw["role"],
            content=normalize_content(
                raw.get("content"), raw["role"], allow_images=allow_images
            ),
        )
        if "reasoning_content" in raw:
            if not isinstance(raw["reasoning_content"], str):
                raise AdapterError("reasoning_content must be text")
            message["reasoning_content"] = raw["reasoning_content"]
        if raw.get("tool_calls"):
            if message["role"] != "assistant" or not isinstance(
                raw["tool_calls"], list
            ):
                raise AdapterError("tool_calls require an assistant message")
            calls = []
            for call in raw["tool_calls"]:
                if (
                    not isinstance(call, dict)
                    or call.get("type") != "function"
                    or not isinstance(call.get("function"), dict)
                ):
                    raise AdapterError("unsupported tool call")
                function = call["function"]
                arguments = function.get("arguments", {})
                if isinstance(arguments, str):
                    try:
                        arguments = json.loads(arguments)
                    except (ValueError, TypeError):
                        raise AdapterError(
                            "tool arguments must be a JSON object"
                        ) from None
                if (
                    not isinstance(arguments, dict)
                    or not isinstance(function.get("name"), str)
                    or not isinstance(call.get("id"), str)
                ):
                    raise AdapterError("invalid function call history")
                calls.append(
                    dict(
                        id=call["id"],
                        type="function",
                        function=dict(
                            name=function["name"], arguments=arguments
                        ),
                    )
                )
            message["tool_calls"] = calls
        if message["role"] == "tool":
            if not isinstance(raw.get("tool_call_id"), str):
                raise AdapterError("tool observations require tool_call_id")
            message["tool_call_id"] = raw["tool_call_id"]
        result.append(message)
    if result[-1]["role"] not in ("user", "tool"):
        raise AdapterError(
            "last message must be a user message or tool observation"
        )
    return result


def validate_options(payload, maximum, allow_images=False):
    """Validate generation controls and select the allowed tools."""
    if (
        not isinstance(payload, dict)
        or payload.get("model", MODEL_ID) != MODEL_ID
    ):
        raise AdapterError("unknown model; use flint")
    if (
        type(payload.get("n", 1)) is not int
        or payload.get("n", 1) != 1
        or type(payload.get("stream", False)) is not bool
    ):
        raise AdapterError("only n=1 and boolean stream are supported")
    stream_options = payload.get("stream_options", {})
    if (
        not isinstance(stream_options, dict)
        or type(stream_options.get("include_usage", False)) is not bool
    ):
        raise AdapterError("invalid stream_options")
    if type(payload.get("parallel_tool_calls", True)) is not bool:
        raise AdapterError("parallel_tool_calls must be boolean")
    for name, default in (
        ("temperature", 0),
        ("top_p", 1),
        ("presence_penalty", 0),
        ("frequency_penalty", 0),
    ):
        value = payload.get(name, default)
        if (
            type(value) not in (int, float)
            or not math.isfinite(value)
            or value != default
        ):
            raise AdapterError(
                "native greedy inference requires {}={}".format(name, default)
            )
    if (
        payload.get("stop") not in (None, [], "")
        or payload.get("logprobs")
        or payload.get("reasoning_effort")
    ):
        raise AdapterError(
            "stop, logprobs and reasoning_effort controls are not supported"
        )
    if payload.get("response_format", {"type": "text"}) != {"type": "text"}:
        raise AdapterError("only text response_format is supported")
    budget = payload.get(
        "max_completion_tokens", payload.get("max_tokens", maximum)
    )
    positive(budget, "max_tokens")
    if (
        "max_tokens" in payload
        and "max_completion_tokens" in payload
        and payload["max_tokens"] != budget
    ):
        raise AdapterError("conflicting token budgets")
    tools = payload.get("tools") or []
    if not isinstance(tools, list) or len(tools) > 256:
        raise AdapterError("tools must be a bounded array")
    names = []
    for tool in tools:
        if (
            not isinstance(tool, dict)
            or tool.get("type") != "function"
            or not isinstance(tool.get("function"), dict)
        ):
            raise AdapterError("only function tools are supported")
        function = tool["function"]
        if not isinstance(function.get("name"), str) or not isinstance(
            function.get("parameters", {}), dict
        ):
            raise AdapterError("invalid function schema")
        names.append(function["name"])
    if len(names) != len(set(names)):
        raise AdapterError("duplicate function names")
    choice = payload.get("tool_choice", "auto")
    if choice == "none":
        tools = []
    elif choice not in ("auto", "required"):
        if (
            not isinstance(choice, dict)
            or choice.get("type") != "function"
            or not isinstance(choice.get("function"), dict)
        ):
            raise AdapterError("unsupported tool_choice")
        tools = [
            tool
            for tool in tools
            if tool["function"]["name"] == choice["function"].get("name")
        ]
        if len(tools) != 1:
            raise AdapterError("forced function is not available")
    if choice == "required" and not tools:
        raise AdapterError("required tool_choice has no tools")
    return (
        normalize_messages(payload.get("messages"), allow_images=allow_images),
        tools,
        min(budget, maximum),
    )


def validate_qwen4_options(payload, maximum, default_effort=DEFAULT_EFFORT):
    """Validate public model aliases and the reasoning effort."""
    if not isinstance(payload, dict):
        raise AdapterError("request payload must be a JSON object")
    model = payload.get("model", MODEL_ID)
    if not isinstance(model, str) or model not in MODEL_ALIASES:
        raise AdapterError("unknown model; use flint, qwen4, or qwen4-35b-a3b")
    effort = payload.get("reasoning_effort")
    if effort is None:
        effort = default_effort
    elif not isinstance(effort, str) or effort not in EFFORTS:
        raise AdapterError(
            "unsupported reasoning_effort; expected xhigh, high, low, or off"
        )

    forwarded = dict(payload)
    forwarded["model"] = MODEL_ID
    forwarded.pop("reasoning_effort", None)
    if forwarded.get("response_format") == {"type": "json_object"}:
        forwarded.pop("response_format")
    messages, tools, budget = validate_options(forwarded, maximum)
    return messages, tools, budget, effort
