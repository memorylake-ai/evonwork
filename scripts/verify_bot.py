"""Verify visible multi-turn answers or file tools through the real EvonBot UI."""

import argparse
import contextlib
import json
import os
import re
import secrets
import tempfile
import threading
import time
from pathlib import Path
from unittest.mock import patch

from playwright.sync_api import sync_playwright

from evoninfer import config
from evoninfer.bot import VERSION
from evoninfer.connection import Connection
from evoninfer.studio import StudioServer

# Only sample rendered content in the current turn. Do not count the reasoning
# stream, injected context or the presence of a tool name in ordinary prose.
_FIRST_OUTPUT = """(body, [turn, timeout]) => new Promise((resolve, reject) => {
    let frame;
    const timer = setTimeout(() => {
        cancelAnimationFrame(frame);
        reject(new Error("No visible Work answer or read"));
    }, timeout);
    function finish(kind, value) {
        clearTimeout(timer);
        resolve([kind, value]);
    }
    const root = '[data-chat-turn="' + turn + '"]';
    const visible = node => {
        const box = node.getBoundingClientRect();
        return box.width > 0 && box.height > 0 && box.top < innerHeight &&
            box.bottom > 0 && box.left < innerWidth && box.right > 0 &&
            node.checkVisibility({opacityProperty:true,
                visibilityProperty:true}) && !node.closest('[inert],[aria-hidden=true]');
    };
    function sample() {
        for (const tool of body.querySelectorAll(root +
            '[data-chat-flow-kind="tool-call"] [data-chat-call-id] [data-tool="read"]')) {
            if (visible(tool) && tool.innerText.includes('release.txt'))
                return finish('read', tool.closest('[data-chat-call-id]').dataset.chatCallId);
        }
        for (const answer of body.querySelectorAll(root +
            '[data-chat-flow-kind="assistant-step"] [data-text-interaction-source]')) {
            if (visible(answer) && !answer.closest('[data-step-process],[data-turn-process]') &&
                answer.innerText.trim()) return finish('answer', answer.innerText.trim());
        }
        frame = requestAnimationFrame(sample);
    }
    frame = requestAnimationFrame(sample);
})"""


def verify_read(events, turn, receipt, visible_id):
    """Bind the displayed operation to its own successful disposable file read."""
    calls = [
        data
        for kind, data in events
        if kind == "tool/call" and data["turn"] == turn
    ]
    if len(calls) != 1 or calls[0]["name"] != "read":
        raise ValueError("Expected one Work read in this turn")
    call = calls[0]
    results = [
        data["message"]
        for kind, data in events
        if kind == "tool/result"
        and data["message"]["toolCallId"] == call["callId"]
    ]
    if not (
        (
            visible_id is None
            or (visible_id and call["callId"][-1] == visible_id)
        )
        and Path(json.loads(call["arguments"])["file_path"]).name
        == "release.txt"
        and len(results) == 1
        and not results[0].get("isError")
        and receipt in json.dumps(results[0]["content"])
    ):
        raise ValueError("Unverified Work read or mismatched receipt")


def check_conversation(
    agent,
    editor,
    scenario,
    receipt,
    *,
    turn_timeout_s=180,
    events=None,
    queued=False,
):
    """Read each answer from its own assistant turn and wait for completion."""
    if scenario == "chat":
        agent.get_by_title("Choose the agent preset for your new task").click()
        agent.get_by_text("Chat", exact=True).last.click()
    file_prompt = (
        "Read release.txt in this workspace using the file tool. What is its verification receipt? Reply with the receipt from the file.",
        receipt,
    )
    if scenario == "small-window":
        prompts = [("你能做什么？", None), file_prompt]
    elif scenario == "tools":
        prompts = [file_prompt]
    else:
        prompts = [
            (
                "What is the capital of France? Give just the city name.",
                "Paris",
            ),
            (
                "Which river runs through that city? Give just the river name.",
                "Seine",
            ),
        ]
    turns = []
    for number, (prompt, expected) in enumerate(prompts, 1):
        legacy_start = time.monotonic()
        editor.fill(prompt)
        start = time.monotonic()
        editor.press("Enter")
        timing = {}
        if events is not None:
            if queued:
                # The outer draft must have really entered its read-only queue.
                if editor.is_editable(timeout=1000):
                    raise ValueError("Expected a queued Work submission")
                agent.locator("[data-composer-input]").first.wait_for()
            remaining = max(
                1, (turn_timeout_s - time.monotonic() + start) * 1000
            )
            kind, evidence = agent.locator("body").evaluate(
                _FIRST_OUTPUT, [number, remaining], timeout=remaining
            )
            timing["first_s"] = time.monotonic() - start
            timing["kind"] = kind
        answer = (
            agent.locator(
                f'[data-chat-turn="{number}"][data-chat-flow-kind="assistant-step"]'
            )
            .get_by_text(
                re.compile(re.escape(expected), re.I)
                if expected
                else re.compile(r"[\u3400-\u9fff]")
            )
            .last
        )
        answer.wait_for(
            timeout=max(1, (turn_timeout_s - time.monotonic() + start) * 1000)
        )
        agent.locator(
            f'[data-turn-tail="{number}"][data-actions-reveal]'
        ).wait_for(
            timeout=max(1, (turn_timeout_s - time.monotonic() + start) * 1000)
        )
        completed = time.monotonic()
        if events is not None:
            timing["complete_s"] = completed - start
            timing["read_verified"] = expected == receipt
            if expected == receipt:
                verify_read(
                    list(events()),
                    number,
                    receipt,
                    evidence if kind == "read" else None,
                )
            elif kind != "answer":
                raise ValueError("Unexpected tool in Work greeting")
            if kind == "answer":
                final = agent.locator(
                    f'[data-chat-turn="{number}"][data-chat-flow-kind="assistant-step"] [data-text-interaction-source]'
                ).all_inner_texts()
                if not any(text.strip().startswith(evidence) for text in final):
                    raise ValueError("Unverified first Work answer")
        turns.append(
            {
                **({"output": timing} if timing else {}),
                "turn": number,
                "expected": expected or "Visible Chinese reply",
                "visible_after_s": round(completed - legacy_start, 2),
            }
        )
    return turns, answer


def verify(options):
    """Run a private, two-mode browser session using an operator-selected engine."""
    key = config.api_key()
    engine = Connection(options.api_url, key)
    before = engine.request("/nano/diagnostics", timeout=10)
    worker = before.get("worker_pid")
    receipt = "EV-" + secrets.token_hex(4).upper()
    with (
        tempfile.TemporaryDirectory(prefix="evoninfer-verify-") as tmp,
        patch.dict(
            os.environ,
            {
                "EVONINFER_HOME": str(Path(tmp) / "studio"),
                "EVONINFER_API_KEY": key,
            },
        ),
    ):
        folder = Path(tmp) / "studio/work/workspace"
        folder.parent.parent.mkdir(mode=0o700)
        folder.mkdir(mode=0o700, parents=True)
        (folder / "release.txt").write_text(
            "Verification receipt: " + receipt + "\n"
        )
        studio = StudioServer(0, options.api_url)
        server = threading.Thread(target=studio.serve_forever, daemon=True)
        server.start()
        try:
            with sync_playwright() as pw:
                browser = pw.chromium.launch(executable_path=options.chromium)
                page = browser.new_page(
                    viewport={"width": 1920, "height": 1080},
                    locale="en-US",
                    color_scheme="dark",
                    reduced_motion="reduce",
                )
                page.set_default_timeout(45_000)
                page.goto(studio.launch_url())
                agent = page.frame_locator("#bot-client").frame_locator(
                    "iframe"
                )
                editor = agent.locator("[contenteditable=true]").first
                editor.wait_for()
                if options.screenshots:
                    options.screenshots.mkdir(parents=True, exist_ok=True)
                    page.screenshot(
                        path=options.screenshots / "bot-entry.png",
                        animations="disabled",
                    )
                turns, answer = check_conversation(
                    agent, editor, options.scenario, receipt
                )
                page.get_by_role("button", name="Server", exact=True).click()
                page.get_by_role(
                    "heading", name="Server overview", exact=True
                ).wait_for()
                page.get_by_role("button", name="Work", exact=True).click()
                answer.wait_for()
                page.reload()
                answer.wait_for()
                status = studio.bot.status()
                calls = status["calls"]
                if len(calls) < 2 or any(
                    c["status"] != 200 or c["outcome"] != "complete"
                    for c in calls
                ):
                    raise RuntimeError(
                        "The two successful model calls could not be verified"
                    )
                if options.screenshots:
                    page.get_by_role("button", name="Model activity").click()
                    page.locator(".bot-calls li").first.wait_for()
                    page.screenshot(
                        path=options.screenshots / "bot-conversation.png",
                        animations="disabled",
                    )
                browser.close()
                return {
                    "harness_version": VERSION,
                    "model": status["model"],
                    "scenario": options.scenario,
                    "turns": turns,
                    **(
                        {"receipt": receipt, "receipt_read_from_file": True}
                        if options.scenario in ("tools", "small-window")
                        else {}
                    ),
                    "mode_switch_restored": True,
                    "reload_restored": True,
                    "calls": calls,
                }
        finally:
            studio.shutdown()
            studio.server_close()
            server.join(5)
            if not worker:
                with contextlib.suppress(ConnectionError):
                    current = engine.request("/nano/diagnostics", timeout=10)
                    if current.get("worker_pid") and current.get(
                        "runtime_id"
                    ) == before.get("runtime_id"):
                        engine.request("/nano/unload", "POST", {}, timeout=15)


def main():
    """Run a bounded verification against an existing local model."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--api-url", default="http://127.0.0.1:18767/v1")
    parser.add_argument(
        "--scenario",
        choices=("tools", "chat", "agent-chat", "small-window"),
        default="tools",
    )
    parser.add_argument("--chromium", default=os.environ.get("CHROMIUM_PATH"))
    parser.add_argument("--output", type=Path)
    parser.add_argument("--screenshots", type=Path)
    options = parser.parse_args()
    result = json.dumps(verify(options), indent=2) + "\n"
    if options.output:
        options.output.write_text(result)
    print(result, end="")


if __name__ == "__main__":
    main()
