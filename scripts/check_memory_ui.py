"""Exercise a real Work session across natural compaction under signed IQ1."""

import json
import subprocess
import sys
from pathlib import Path
from unittest.mock import patch

import check_memory_dialogue as dialogue
import screen_work_live as live
from agent_32k_cases import sha
from perf_journal import save

from evoninfer.work_memory import Memory

NOTE = f"Remember the release receipt {live.RECEIPT} for this project. Reply only OK."
ORIGINAL = live.notes


def prompts():
    """Keep the receipt in one short eligible turn before the long excerpts."""
    yield NOTE
    for text in ORIGINAL():
        yield text[text.index("Here is another") :]


def run(output):
    """Keep the UI acceptance distinct from gateway timing and exact match."""
    if output.exists():
        raise FileExistsError(output)
    source = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], text=True
    ).strip()
    captures = []
    original = Memory.prepare
    server = live.screen_mac16.server

    def observe(self, event, messages, budget):
        projected, refs = original(self, event, messages, budget)
        captures.append(
            dict(prompt=sha(event["text"]), refs=refs, budget=budget)
        )
        return projected, refs

    def signed(_driver, tier, _target, data, *, expected_draft):
        return server(
            str(Path(dialogue.__file__).resolve()),
            tier,
            True,
            data,
            expected_draft=expected_draft,
        )

    try:
        with (
            patch.object(live.screen_mac16, "server", signed),
            patch.object(live, "notes", prompts),
            patch.object(Memory, "prepare", observe),
        ):
            live.run(output)
    finally:
        data = json.loads(output.read_text())
        data.update(source=source, observations=captures, weight=dialogue.LABEL)
        data["passed"] = bool(
            data.get("visible")
            and data.get("recalled")
            and not data["blocked"]
            and any(s["summary"] for s in data["streams"])
            and any(
                c["prompt"] == sha(live.RECALL) and c["refs"] for c in captures
            )
        )
        save(output, data)
    if not data["passed"]:
        raise ValueError(
            "Expected visible exact receipt and matching memory after natural compaction"
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]))
