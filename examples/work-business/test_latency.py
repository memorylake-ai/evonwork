"""Regression checks for the native Office clock and timing verdict."""

import json
import tempfile
import unittest
from pathlib import Path

from latency import checks, observe


class DesktopTests(unittest.TestCase):
    """Reject delayed, partial and fabricated success paths."""

    def test_observe(self):
        events = [
            {"type": "turn/start", "time": 1000},
            {"type": "tool/call", "time": 6500},
            {
                "type": "assistant/message",
                "data": {
                    "message": {
                        "content": [
                            {"type": "thinking", "thinking": "private"},
                            {"type": "text", "text": "已完成"},
                        ]
                    }
                },
            },
            {"type": "turn/end", "data": {"reason": {"kind": "completed"}}},
        ]
        with tempfile.TemporaryDirectory() as d:
            screen = Path(d) / "ui"
            title = ["AXStaticText", "", "", "已完成"]
            copy = ["AXButton", "Copy", "", ""]
            text = ["AXStaticText", "", "", "已完"]
            screen.write_text(
                "\n".join(
                    json.dumps(r)
                    for r in [[0.1, [title, copy]], [9, [title, copy, text]]]
                )
            )
            row = observe(
                dict(
                    submit_ms=900,
                    completed=True,
                    requests=[{"first_event_ms": 199}],
                ),
                events,
                screen,
            )
            self.assertEqual(row["first_text_s"], 9)
            self.assertEqual(row["answer"], "已完成")
            self.assertAlmostEqual(row["submit_to_tool_s"], 5.6)
            self.assertFalse(checks(row, False)["progress"])
            deferred = observe(
                dict(completed=True, requests=[]),
                events,
                screen,
                include_ttft=False,
            )
            self.assertTrue(deferred["final_answer_visible"])
            self.assertNotIn("first_text_s", deferred)
            self.assertNotIn("model_first_event_ms", deferred)
            self.assertFalse(observe(row, events[:-1], screen)["completed"])

    def test_deadlines(self):
        row = dict(
            attempts=1,
            efficiency={"setup_calls": 0},
            denied_actions=0,
            tool_errors=0,
            requests=[{}],
            tools=[{}],
            launch_s=3.0,
            first_text_s=2,
            final_answer_start_s=3,
            model_first_event_ms=1800,
            elapsed_s=15,
            completed=True,
        )
        self.assertTrue(all(checks(row, False).values()))
        for name, val in [
            ("elapsed_s", 15.01),
            ("launch_s", 3.000001),
            ("launch_s", 0),
            ("launch_s", float("nan")),
            ("attempts", 2),
            ("efficiency", {"setup_calls": 1}),
            ("efficiency", {}),
            ("completed", False),
            ("denied_actions", 1),
            ("model_first_event_ms", 2001),
            ("final_answer_start_s", None),
        ]:
            self.assertFalse(
                all(checks(dict(row, **{name: val}), False).values())
            )
        self.assertFalse(checks(row, True)["completion"])
        self.assertTrue(checks(dict(row, file_seen_s=14), True)["completion"])


if __name__ == "__main__":
    unittest.main()
