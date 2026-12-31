"""Upgrade and real first-request regressions for the desktop client."""

import json

import pytest

from evoninfer import (
    config,
    preferences,
    profiles,
    setup_baseline,
    setup_runtime,
)
from evoninfer.engine import lts
from evoninfer.store import Store


@pytest.fixture
def legacy(tmp_path, monkeypatch):
    monkeypatch.setenv("EVONINFER_HOME", str(tmp_path / "private"))
    monkeypatch.setattr(
        setup_runtime,
        "installation",
        lambda: dict(
            engine_provider="evonmaxinfer",
            gguf_available=True,
            available=False,
            minimum="15.0",
            dependencies=False,
            sparse_rows=True,
        ),
    )
    store = Store()
    library = tmp_path / "separate library"
    package = library / "evoninfer-models" / "evon-weights" / lts.WEIGHTS
    package.mkdir(parents=True)
    (package / "shard").write_bytes(b"existing")
    choice = dict(
        intent="serve",
        variant="GGUF UD-IQ1_S",
        weight_release=lts.WEIGHTS,
        kernel="standard",
        draft=False,
        workload="agent",
        slots=1,
        total_mib=0,
        context=32768,
        prompt_batch=128,
        library=str(library),
    )
    store.set(
        "setup_last_ready",
        dict(choice=choice, profile_id="old", settings_revision=1),
    )
    store.set("setup_job", dict(state="paused", choice=choice))
    store.set(
        "engine_preferences",
        dict(revision=1, profile=dict(slots=4, disk_mib=0)),
    )
    store.set("server_start", dict(state="failed"))
    store.set("background_enabled", True)
    store.set("local_endpoint", "http://127.0.0.1:19990/v1")
    store.set(
        profiles.KEY,
        dict(
            items=[dict(id="old", choice=choice)],
            default="old",
            downloads=[dict(state="queued", choice=choice)],
        ),
    )
    store.set("setup_file_receipts", {"shard": "receipt"})
    store.set("work_start_folder", "private-work")
    return store, library, package


def test_upgrade_only_once(legacy):
    store, library, package = legacy
    setup_baseline.initialize(store)
    assert store.setting(setup_baseline.BASELINE) == dict(library=str(library))
    assert (package / "shard").read_bytes() == b"existing"
    assert store.setting("setup_file_receipts") == {"shard": "receipt"}
    assert store.setting("work_start_folder") == "private-work"
    for key in setup_baseline.OBSOLETE:
        if key != "engine_preferences":
            assert store.setting(key, None) is None
    profile = preferences.read(store)["profile"]
    assert profile["disk_mib"] > 0 and profile["port"] == 19990
    store.set(profiles.KEY, dict(items=[dict(id="new")]))
    store.set("setup_job", dict(state="paused"))
    setup_baseline.initialize(store)
    assert store.setting(profiles.KEY)["items"] == [dict(id="new")]
    assert store.setting("setup_job")["state"] == "paused"


def test_unmounted_library_and_active_download(legacy):
    import fcntl

    store, library, _ = legacy
    library.rename(library.with_name("unmounted"))
    with store.path.with_suffix(".downloads.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        setup_baseline.initialize(store)
        assert not store.setting(setup_baseline.BASELINE)
        assert store.setting(profiles.KEY)["default"] == "old"
    setup_baseline.initialize(store)
    assert store.setting(setup_baseline.BASELINE) == dict(library="")


def test_standard_manifest_and_scoped_direct_chat():
    pytest.importorskip("aiohttp")
    from evoninfer.bot_gateway import direct_chat

    (card,) = json.loads((config.DATA / "work-standard.json").read_bytes())[
        "cartridges"
    ]
    names = [x["function"]["name"] for x in card["tools"]]
    assert names == sorted(set(names)) and len(names) == 40
    assert {"read", "browser_open", "computer_use", "memory_lookup"} <= set(
        names
    )
    (system,) = card["messages"]
    assert system["role"] == "system" and "/Users/" not in json.dumps(card)

    def user(text):
        return dict(role="user", content=text)

    suffix = [
        user(
            "<system-reminder>\nThe following information describes your current session:\n\nCurrent working directory: private\n</system-reminder>"
        ),
        user(
            "<system-reminder>\nA skill is a reusable set of task-specific instructions.\n</system-reminder>"
        ),
        user("Time sampled while preparing turn 1, step 1: today"),
    ]
    hello = user("你是谁")
    full = dict(
        tools=card["tools"],
        messages=[system, hello, *suffix],
        tool_choice="auto",
    )
    for changes in [
        dict(messages=[system, user("你是谁？请读取 notes.txt"), *suffix]),
        dict(messages=[system, hello, *suffix, hello]),
        dict(messages=[dict(role="system", content="private"), hello, *suffix]),
        dict(messages=[system, user([dict(type="image_url")]), *suffix]),
        dict(tool_choice="required"),
    ]:
        request = full | changes
        assert not direct_chat(request) and request == full | changes
    assert direct_chat(full)
    assert "tools" not in full and "tool_choice" not in full
    assert full["reasoning_effort"] == "off" and full["messages"][1] == hello
    assert "EvonBot" in full["messages"][0]["content"]
    assert "private" not in json.dumps(full)


def test_explanation_keeps_standard_contract_and_original_history():
    pytest.importorskip("aiohttp")
    from copy import deepcopy
    from pathlib import Path

    from evoninfer.bot_gateway import (
        compact_explanation,
        standard_cartridge,
        work_request,
    )

    def user(s):
        return {"role": "user", "content": s}

    card = standard_cartridge()
    reminders = json.loads(
        Path(__file__).with_name("work-standard-reminders.json").read_text()
    )
    for q in [
        "请简要介绍光合作用。",
        "用一句话解释为什么天空是蓝色的。",
        "Briefly describe evaporation.",
    ]:
        history = [*card["messages"], user(q), *map(user, reminders)]
        payload = dict(
            messages=history,
            tools=list(reversed(card["tools"])),
            reasoning_effort="low",
        )
        original = deepcopy(payload)
        assert compact_explanation(payload)
        assert history == original["messages"]
        assert payload["messages"][:2] == history[:2]
        assert len(payload["messages"]) == 3
        assert (
            payload["tools"] == original["tools"]
            and len(payload["tools"]) == 40
        )
        assert (
            payload["reasoning_effort"] == "low"
            and work_request(payload["messages"]) == q
        )
        for index in range(2, 5):
            changed = deepcopy(original)
            changed["messages"][index]["content"] = (
                changed["messages"][index]["content"]
                .replace("available", "unavailable")
                .replace("workspace-write", "read-only")
            )
            assert changed != original and not compact_explanation(changed)
        custom = deepcopy(original)
        custom["tools"][0]["function"]["description"] = "custom"
        assert not compact_explanation(custom)
        for change in (
            dict(messages=history + [user("continue")]),
            dict(tools=[]),
            dict(tool_choice="required"),
            dict(response_format={"type": "json_object"}),
        ):
            assert not compact_explanation(original | change)
    for q in [
        "简单解释我的文档",
        "用一句话介绍最新天气",
        "Briefly explain my project",
        "用一句话解释 @file.txt",
        "请简要说明如何执行命令",
        "解释一下",
    ]:
        request = dict(
            messages=[*card["messages"], user(q), *map(user, reminders)],
            tools=card["tools"],
        )
        assert not compact_explanation(request)


def test_brief_explanation_limits_reasoning_only_on_the_work_route():
    pytest.importorskip("aiohttp")
    from pathlib import Path
    from types import SimpleNamespace

    from evoninfer.bot_gateway import compact_explanation, standard_cartridge
    from evoninfer.engine import maxinfer

    card = standard_cartridge()
    reminders = json.loads(
        Path(__file__).with_name("work-standard-reminders.json").read_text()
    )
    payload = dict(
        model=config.MODEL,
        messages=[
            *card["messages"],
            *[
                dict(role="user", content=t)
                for t in ["Briefly explain photosynthesis", *reminders]
            ],
        ],
        tools=card["tools"],
        max_tokens=4096,
    )
    for changes in [
        dict(reasoning_effort="high"),
        dict(nanoattention_options={"custom": True}),
    ]:
        assert not compact_explanation(payload | changes)
    assert compact_explanation(payload)
    backend = SimpleNamespace(maximum=4096, effort="low")

    def request(**kw):
        return maxinfer.Backend.prepare_scoped(backend, payload | kw, "work")[0]

    assert "chat_template_kwargs" not in request()
    payload["nanoattention_options"]["fit_output_to_context"] = True
    wire = request()
    assert wire["chat_template_kwargs"] == {"reasoning_budget": 8}
    assert wire["reasoning_effort"] == "low" and wire["max_tokens"] == 4096
    assert wire["tools"] == card["tools"]
    for changes in [
        dict(tools=[]),
        dict(reasoning_effort="high"),
        dict(tool_choice="required"),
        dict(
            nanoattention_options={"fit_output_to_context": True},
            chat_template_kwargs={"reasoning_budget": 1},
        ),
    ]:
        assert "chat_template_kwargs" not in request(**changes)
