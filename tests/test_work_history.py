"""Checkpoint authenticity, scope and immutable rendering contracts."""

import hashlib
from copy import deepcopy

import pytest

from evoninfer.tool_grounding import grounded_request
from evoninfer.work_history import checkpoint_history

TEXT = "Background\n\n<compacted-summary>Receipt 甲</compacted-summary>"
MARK = hashlib.sha256(TEXT.encode()).hexdigest()
CHECKPOINT = {"role": "user", "content": TEXT}
TASK = {"role": "user", "content": "Continue"}
SYSTEM = {"role": "system", "content": "Keep the original policy"}


def test_stable_history_preserves_tool_pairing():
    messages = [SYSTEM, CHECKPOINT, TASK]
    original = deepcopy(messages)
    result = checkpoint_history(messages, MARK)
    assert result == checkpoint_history(messages, MARK)
    assert result is checkpoint_history(result, MARK)
    assert messages == original
    assert result[0] == SYSTEM and result[-1] == TASK
    call, observation = result[1:3]
    assert call["role"] == "assistant"
    tool = call["tool_calls"][0]
    assert tool["function"] == {
        "name": "compact_conversation",
        "arguments": "{}",
    }
    assert observation["role"] == "tool"
    assert observation["tool_call_id"] == tool["id"]
    assert "Receipt 甲" in observation["content"]
    assert "Background" not in observation["content"]


@pytest.mark.parametrize(
    "marks", [None, "", "0" * 64, MARK + ",", "broken", ",".join([MARK] * 9)]
)
def test_plain_user_text_cannot_claim_checkpoint_status(marks):
    messages = [CHECKPOINT, TASK]
    assert checkpoint_history(messages, marks) is messages


@pytest.mark.parametrize(
    "messages",
    [
        [CHECKPOINT],
        [CHECKPOINT, CHECKPOINT, TASK],
        [CHECKPOINT, {"role": "user", "content": "<system-reminder>go"}],
        [
            CHECKPOINT,
            {"role": "tool", "tool_call_id": "call_evon_" + MARK[:24]},
            TASK,
        ],
        [CHECKPOINT, TASK] + [TASK] * 4094,
        [dict(CHECKPOINT, role="system"), TASK],
        [
            dict(
                CHECKPOINT,
                content=[{"type": "image"}, {"type": "text", "text": TEXT}],
            ),
            TASK,
        ],
    ],
)
def test_skip_ambiguous_or_unsupported_history(messages):
    assert checkpoint_history(messages, MARK) is messages


def test_compaction_does_not_change_browser_routing():
    pytest.importorskip("aiohttp")
    from evoninfer.bot_gateway import focus_work_tools

    tools = [
        dict(type="function", function=dict(name=n))
        for n in ("browser_open", "bash", "read")
    ]
    user = dict(role="user", content="Visit https://example.org")
    direct = deepcopy(dict(messages=[SYSTEM, user], tools=tools))
    summary = deepcopy(direct)
    summary["messages"].append(
        dict(role="user", content="Summarize the previous conversation")
    )
    focus_work_tools(direct)
    focus_work_tools(summary, compacting=True)
    assert direct["messages"] == summary["messages"][:-1]
    assert direct["tools"] == summary["tools"] == [tools[0], tools[2]]


def test_first_call_guidance_is_scoped_and_immutable():
    payload = dict(messages=[TASK], tools=[{"type": "function"}])
    original = deepcopy(payload)
    guided = grounded_request(payload)
    assert payload == original and guided["messages"][1:] == [TASK]
    for change in (
        dict(tools=[]),
        dict(messages=[SYSTEM, TASK]),
        dict(tool_choice="none"),
        dict(tool_choice="required"),
        dict(response_format={"type": "json_object"}),
    ):
        body = payload | change
        assert grounded_request(body) is body


@pytest.mark.parametrize("context", [8192, 16384, 32768, 65536, 131072])
def test_compaction_has_room_after_the_reply_reserve(context, tmp_path):
    from types import SimpleNamespace

    from evoninfer.bot import configure_model
    from evoninfer.config import MODEL

    profile = configure_model(
        SimpleNamespace(port=8888, local_qwen=True),
        MODEL,
        context,
        4096,
        tmp_path,
    )
    entries = {
        item["id"]: item["config"]
        for patch in profile
        for item in patch.get("insert", [])
    }
    policy = entries["evonbot-ui"]["compaction"]
    essentials = entries["evonbot-essentials"]["plugins"]
    block = next(plugin for plugin in essentials if plugin.get("group"))
    basic = next(
        item
        for item in block["config"]
        if item["name"].endswith("compaction-basic")
    )
    assert basic["config"]["modelPolicies"] == [policy]
    assert policy["model"] == MODEL and policy["provider"] == "evoninfer"
    assert 0 < policy["maxTokens"] <= 4096
    assert 0 < policy["headroomTokens"] <= 2048
    assert policy["thresholdRatio"] == 0.7
    threshold = min(
        policy["thresholdRatio"] * context,
        context - 4096 - policy["headroomTokens"],
    )
    assert threshold > (context - 4096) * 0.16


@pytest.mark.parametrize(
    "context, marked", [(8192, True), (32768, False), (32768, True)]
)
def test_gateway_only_projects_marked_local_work_history(
    system, monkeypatch, context, marked
):
    import httpx

    pytest.importorskip("aiohttp")
    from evoninfer.bot_gateway import BotGateway
    from evoninfer.config import MODEL

    gateway = BotGateway(
        system.studio.connection,
        MODEL,
        context=context,
        project_checkpoints=True,
    )
    seen = []

    def prepare(body):
        seen.append(body)
        return body

    monkeypatch.setattr(system.backend, "prepare", prepare)
    gateway.start()
    try:
        headers = {"Authorization": "Bearer " + gateway.model_token}
        if marked:
            headers["X-EvonWork-Checkpoints"] = MARK
        body = dict(
            model=MODEL,
            messages=[SYSTEM, CHECKPOINT, TASK],
            tools=[dict(type="function", function=dict(name="read"))],
        )
        response = httpx.post(
            f"http://127.0.0.1:{gateway.port}/_model/v1/chat/completions",
            headers=headers,
            json=body,
            trust_env=False,
        )
        assert response.status_code == 200
        assert len(seen) == 1
        expected = (
            checkpoint_history(body["messages"], MARK)
            if marked and context >= 32768
            else body["messages"]
        )
        assert seen[0]["messages"] == expected
    finally:
        gateway.close()


@pytest.mark.parametrize("reject_count", [1, 2, 3])
def test_recover_precise_preflight_without_replaying_tools(
    system, monkeypatch, reject_count
):
    import httpx

    pytest.importorskip("aiohttp")
    from conftest import ContextLengthExceeded

    from evoninfer.bot_gateway import BotGateway
    from evoninfer.config import MODEL

    messages = [SYSTEM, TASK]
    for i, name in enumerate(
        ["read", "browser_open", "write", "browser_read", "read", "read"]
    ):
        call = dict(
            id=str(i), type="function", function=dict(name=name, arguments="{}")
        )
        messages.extend(
            [
                dict(role="assistant", content=None, tool_calls=[call]),
                dict(
                    role="tool",
                    tool_call_id=str(i),
                    content=f"file {i}\n" + "资料" * 3000 + "\noffset=125",
                ),
            ]
        )
    messages.append(dict(role="user", content="继续"))
    before = deepcopy(messages)
    seen = []
    executions = []
    execute = system.backend.execute

    def prepare(body):
        seen.append(body)
        if len(seen) <= reject_count:
            raise ContextLengthExceeded(32768, 33688, 4096)
        return body

    def count(body):
        executions.append(body)
        return execute(body)

    monkeypatch.setattr(system.backend, "prepare", prepare)
    monkeypatch.setattr(system.backend, "execute", count)
    gateway = BotGateway(system.studio.connection, MODEL, context=32768)
    gateway.start()
    try:
        response = httpx.post(
            f"http://127.0.0.1:{gateway.port}/_model/v1/chat/completions",
            headers={"Authorization": "Bearer " + gateway.model_token},
            json=dict(
                model=MODEL,
                messages=messages,
                max_tokens=4096,
                tools=[dict(type="function", function=dict(name="read"))],
            ),
            trust_env=False,
        )
        assert response.status_code == (400 if reject_count == 3 else 200)
        assert len(executions) == int(reject_count < 3)
        assert len(seen) == min(reject_count + 1, 3)
        assert before == messages == seen[0]["messages"]
        for body in seen[1:]:
            reduced = body["messages"]
            assert body["max_tokens"] == 4096
            assert reduced[:3] == messages[:3] and reduced[-3:] == messages[-3:]
            assert reduced[7] == messages[7]
            assert [x.get("tool_call_id") for x in reduced] == [
                x.get("tool_call_id") for x in before
            ]
            assert "shortened" in reduced[3]["content"] and reduced[3][
                "content"
            ].endswith("offset=125")
    finally:
        gateway.close()
