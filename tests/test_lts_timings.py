"""Phase timing must be scoped to a single request and separate from path grading."""

from types import SimpleNamespace

import pytest

from evoninfer.telemetry import Measurement


def sample(**change):
    row = (
        dict(
            request_id="evon-4",
            prompt_tokens=27688,
            completion_tokens=32,
            ttft_ms=68123.25,
            decode_ms=600,
        )
        | change
    )
    reply = dict(
        usage=dict(prompt_tokens=27688, completion_tokens=32),
        nanoattention={},
    )
    meter = Measurement("/v1/chat/completions")
    meter.engine_provenance(
        SimpleNamespace(read=lambda _: row), "evon-4", reply
    )
    assert meter.data["provenance_status"] == "unavailable"
    return reply["nanoattention"]


def test_phase_ms_in_signed_report_units_without_inventing_token_sources():
    assert sample() == dict(prefill_seconds=68.12325, decode_seconds=0.6)
    assert sample(decode_ms=0)["decode_seconds"] == 0


@pytest.mark.parametrize(
    "bad", [True, None, float("nan"), float("inf"), -1, "35", 10**500]
)
def test_bad_timings_stay_absent(bad):
    assert sample(ttft_ms=bad, decode_ms=bad) == {}


@pytest.mark.parametrize(
    "mismatch",
    [
        {"request_id": "evon-3"},
        {"prompt_tokens": 27687},
        {"completion_tokens": 31},
        {"prompt_tokens": 27688.0},
    ],
)
def test_reject_different_request(mismatch):
    assert sample(**mismatch) == {}
