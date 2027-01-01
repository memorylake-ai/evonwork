"""Check that an early reference to the file does not satisfy first-answer timing."""

import json
from pathlib import Path


def test_explanation_of_a_read_is_not_a_read(monkeypatch):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    from review_work_turns import review

    rows = []
    for phase in ("first", "restart"):
        turns = []
        for n in (1, 2):
            first = "Receipt in release.txt" if n == 1 else "EV-TEST"
            turns.append(
                dict(
                    n=n,
                    receipt_verified=True,
                    cumulative_calls=["read"],
                    reply="Receipt in [release.txt](release.txt) is EV-TEST"
                    if n == 1
                    else "EV-TEST",
                    samples=[
                        [0.5, ["Think\nRead release.txt next"], []],
                        [2.5 if n == 1 else 0.9, [], [first]],
                    ],
                    requests=[dict(status=200)],
                    complete_s=3.0,
                )
            )
        rows.append(dict(events=turns, phase=phase, receipt="EV-TEST"))
    verdict = review(json.dumps(dict(installer={}, rows=rows)).encode())
    assert not verdict["passed"]
    assert [o["first_answer_s"] for o in verdict["observations"]] == [
        2.5,
        0.9,
        2.5,
        0.9,
    ]
    assert [o["passed"] for o in verdict["observations"]] == [
        False,
        True,
        False,
        True,
    ]
