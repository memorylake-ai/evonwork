"""AX-01/05 inert first-proposal diagnostic. No answer labels enter generation."""

import json

import measure_mac_tools as tools
import screen_tool_abstention as negative
import split_tool_protocol as protocol
from agent_32k_cases import fingerprint as fingerprint
from check_agent_32k import require
from perf_journal import sha

from evoninfer import structured


def negatives():
    """Use a disjoint offset from the original stride-zero and stride-four samples."""
    path = tools.ROOT / negative.FILE
    require(sha(path) == negative.DIGEST, "Negative input changed")
    rows = tools.read_rows(path)
    require(len(rows) == 240, "Wrong negative cohort")
    for index in range(3, 240, 8):
        item = rows[index]
        require(item["id"] == f"irrelevance_{index}", "Wrong negative ID")
        (fn,) = item["function"]
        function = dict(
            fn,
            name=fn["name"].replace(".", "_"),
            parameters=tools.schema(fn["parameters"], tools.TYPES),
        )
        yield (
            item["id"],
            dict(
                model=tools.config.MODEL,
                messages=item["question"][0],
                tools=tools.tools_for([function]),
                user="demo",
                stream=True,
                temperature=0,
                reasoning_effort="off",
                max_tokens=160,
            ),
        )


def evaluate(body, submit):
    """A pure replayable state machine. Never choose by the desired answer."""
    row = dict(finish="stop", tool_calls=[], calls=[])
    request = protocol.selector(body)
    for step in ("selection", "arguments"):
        call = dict(step=step)
        row["calls"].append(call)
        submit(request, call)
        if "error" in call:
            return dict(row, error=call["error"], failure="request")
        if call["finish"] == "length":
            return dict(row, finish="length", failure="truncated")
        try:
            structured.verify(
                call["message"], call["finish"], structured.schema(request)
            )
            text = call["message"]["content"]
            if step == "selection":
                decision = json.loads(text)
                row["operation"] = decision["operation"]
                budget = body["max_tokens"] - call["usage"]["completion_tokens"]
                request = protocol.arguments(body, decision, budget)
                if request is None:
                    return dict(row, abstained=True)
            else:
                action = protocol.proposal(body, decision, text)
                return dict(row, finish="tool_calls", tool_calls=[action])
        except (ValueError, TypeError, KeyError) as exc:
            return dict(row, failure=step, detail=str(exc)[:120])
    raise RuntimeError("Missing terminal decision")
