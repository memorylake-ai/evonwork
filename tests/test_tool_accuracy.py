"""First-call grading for the LTS product API."""

import json
from pathlib import Path

import pytest


@pytest.fixture
def gate(monkeypatch):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    import tool_accuracy

    return tool_accuracy


def call(args):
    return dict(
        finish="tool_calls",
        tool_calls=[
            dict(
                id="a",
                type="function",
                function=dict(name="book_trip", arguments=args),
            )
        ],
    )


def test_nested_alternatives_are_not_array_arguments(gate):
    expected = {
        "book.trip": {
            "range": [{"min": [10, 11], "max": [20]}],
            "flag": [True, ""],
            "order": [[2, 1]],
        }
    }
    good = dict(range=dict(min=11, max=20), order=[2, 1])
    assert gate.verdict(call(json.dumps(good)), expected) == "pass"
    for change in [
        dict(range={"min": [11], "max": [20]}),
        dict(range={"min": 11}),
        dict(range={"min": 11, "max": 20, "id": 1}),
        dict(order=[1, 2]),
        dict(flag=1),
        dict(flag="True"),
        dict(note=""),
    ]:
        assert (
            gate.verdict(call(json.dumps({**good, **change})), expected)
            != "pass"
        )


def test_logged_status_cannot_override_a_failed_call(gate):
    truth = {"book.trip": {"a": [1]}}
    actual = call('{"a":1}')
    for row in [
        dict(actual, error="timeout"),
        dict(actual, finish="stop"),
        dict(actual, tool_calls=actual["tool_calls"] * 2),
        call('{"a":0,"a":1}'),
        call("{"),
        call({}),
        dict(actual, tool_calls=None),
    ]:
        assert gate.verdict(dict(row, reason="pass"), truth) != "pass"


def test_first_attempt_floor_and_identity(gate):
    import tool_qualification as policy

    expected = [
        (str(i), {"prompt": i}, {"book.trip": {"a": [1]}}) for i in range(200)
    ]
    rows = [
        dict(call('{"a":1}'), id=key, fixture_sha256=gate.fingerprint(body))
        for key, body, _ in expected
    ]
    assert policy.MINIMUM == 186 and policy.PERCENT == 93
    assert not policy.score(rows[:25], expected)["eligible"]
    assert not policy.score(rows[:-1], expected)["eligible"]
    for i in range(14):
        rows[i]["error"] = "timeout"
    boundary = policy.score(rows, expected)
    assert boundary["correct"] == boundary["required"] == 186
    assert boundary["eligible"]
    policy.require_eligible(boundary)
    assert not policy.unreachable(policy.score(rows[:25], expected))
    legacy = gate.score(rows, expected)
    assert legacy["required"] == 198 and not legacy["eligible"]
    old_inputs = {"measure": policy.LEGACY_MEASURE}
    new_inputs = {
        "measure": "new",
        "qualification": policy.sha(Path(policy.__file__)),
    }
    with pytest.raises(ValueError, match="qualification policy"):
        policy.verify(rows, expected, boundary, {})
    assert policy.verify(rows, expected, legacy, old_inputs) == boundary
    assert policy.verify(rows, expected, boundary, new_inputs) == boundary
    for recorded, inputs in [
        (legacy, new_inputs),
        (boundary, old_inputs),
        (dict(legacy, correct=187), old_inputs),
    ]:
        with pytest.raises(ValueError, match="Invalid recorded score"):
            policy.verify(rows, expected, recorded, inputs)
    rows[14]["error"] = "timeout"
    below = policy.score(rows, expected)
    assert below["correct"] == 185 and not below["eligible"]
    with pytest.raises(ValueError, match=r"185/200.*186/200 .*93%"):
        policy.require_eligible(below)
    assert policy.unreachable(policy.score(rows[:25], expected))
    with pytest.raises(ValueError):
        policy.score([rows[1], *rows[1:]], expected)
    with pytest.raises(ValueError):
        policy.score(rows + [rows[0]], expected)


def test_product_gate_rejects_mismatched_engine_and_weights(gate, monkeypatch):
    import check_tool_accuracy as audit

    active = dict(
        context=32768,
        slots=1,
        dflash=False,
        engine_provider="evonmaxinfer",
        engine_version=audit.lts.TAG,
        weight_release=audit.lts.WEIGHTS,
        gguf_variant="GGUF UD-IQ1_S",
        max_tokens=4096,
        engine_limit_bytes=12 << 30,
    )
    data = dict(
        options={},
        startup=dict(status="pass", active=active),
        guard=dict(blocked=False, peak_bytes=10 << 30, limit_bytes=12 << 30),
        tools=[],
        score={},
    )
    for field in ("engine_version", "weight_release", "engine_provider"):
        with monkeypatch.context() as patch:
            patch.setitem(active, field, "unapproved")
            with pytest.raises(ValueError, match="Reader or guard mismatch"):
                audit.grade(data, [], {})
    with pytest.raises(ValueError, match="Wrong cohort size"):
        audit.grade(data, [], {})


def test_product_collector_keeps_200_first_calls_and_negatives_after_failure(
    gate,
):
    import check_tool_accuracy as audit
    import measure_lts_tools as collector

    class Fake:
        def __init__(self):
            self.sent = []

        def request(self, path, method, payload, timeout):
            assert path == "/v1/chat/completions" and method == "POST"
            assert not payload["stream"]
            self.sent.append(payload["user"])
            if len(self.sent) <= 16:
                raise ConnectionError()
            return {
                "choices": [
                    {"finish_reason": "stop", "message": {"content": "no"}}
                ]
            }

    conn = Fake()
    data = dict(tools=[], negatives=[])
    cases = [
        (str(i), dict(user=i, stream=True), {"tool": {}}) for i in range(200)
    ]
    negatives = [(str(i), dict(user=i, stream=True)) for i in range(200, 230)]
    collector.measure(conn, data, cases, negatives, lambda: None)
    assert conn.sent == list(range(230))
    assert data["score"]["attempted"] == 200
    assert data["score"]["correct"] == 0
    assert data["tools"][0]["reason"] == "request-error"
    audit.verify_negatives(data["negatives"], negatives)
    data["negatives"][1] = data["negatives"][0]
    with pytest.raises(ValueError, match="Unverified"):
        audit.verify_negatives(data["negatives"], negatives)


@pytest.mark.parametrize(
    "change,reason",
    [
        ({"error": "timeout"}, "incomplete"),
        ({"content": "  "}, "incomplete"),
        ({"finish": "length"}, "incomplete"),
        ({"legacy_call": {}}, "unwanted"),
        ({"tool_calls": [{"id": "a"}]}, "unwanted"),
    ],
)
def test_abstention_never_credits_errors_or_unwanted_calls(
    gate, change, reason
):
    import measure_lts_tools as collector

    assert (
        collector.abstention({"finish": "stop", "content": "no", **change})
        == reason
    )


def test_audit_reports_both_failures_without_early_exit(gate, monkeypatch):
    import check_tool_accuracy as audit

    def failed_grade(*args):
        raise ValueError("first calls below floor")

    monkeypatch.setattr(audit, "grade", failed_grade)
    with pytest.raises(
        ValueError, match="first calls below floor.*Missing negative cohort"
    ):
        audit.regrade_cohorts({"negatives": []}, [], {}, [])
