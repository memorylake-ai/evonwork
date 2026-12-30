"""Regrade a full local tool ledger before considering a 16 GiB weight pack."""

import argparse
from pathlib import Path

import tool_accuracy as gate
import tool_qualification as policy
from agent_32k_cases import KINDS, fingerprint
from check_agent_32k import require, validate_case
from perf_journal import load, read_receipt, sha

from evoninfer.engine import lts


def grade(data, expected, inputs):
    """Verify raw responses and both separate 32K tasks under the real guard."""
    require(
        "error" not in data and data["options"] == {}, "Not a product API run"
    )
    active = data["startup"]["active"]
    guard = data["guard"]
    require(
        data["startup"]["status"] == "pass"
        and active["context"] == 32768
        and active["slots"] == 1
        and active["dflash"] is False
        and active["engine_provider"] == "evonmaxinfer"
        and active["engine_version"] == lts.TAG
        and active["weight_release"] == lts.WEIGHTS
        and active["gguf_variant"] == "GGUF UD-IQ1_S"
        and active["max_tokens"] == 4096
        and not guard["blocked"]
        and 0
        < guard["peak_bytes"]
        <= guard["limit_bytes"]
        == active["engine_limit_bytes"]
        == 12 << 30,
        "Reader or guard mismatch",
    )
    rows = data["tools"]
    score = policy.verify(rows, expected, data["score"], inputs)
    require(len(rows) == gate.COUNT, "Incomplete tool run")
    failures = []
    for row, (key, body, answer) in zip(rows, expected, strict=True):
        reason = gate.verdict(row, answer)
        require(
            row["input_sha256"] == fingerprint(dict(body, stream=False))
            and row["reason"] == reason,
            "Wire input or verdict mismatch",
        )
        if reason != "pass":
            failures.append((key, reason))
    print(data["name"], score["correct"], "/", gate.COUNT, failures)
    require(
        [c["kind"] for c in data["long"]] == list(KINDS), "Missing 32K tasks"
    )
    for case in data["long"]:
        validate_case(case)
    policy.require_eligible(score)


def verify_negatives(rows, expected):
    """Regrade the independent negative cohort. An error is never an abstention."""
    from measure_lts_tools import abstention

    require(len(rows) == len(expected) == 30, "Missing negative cohort")
    for row, (key, body) in zip(rows, expected, strict=True):
        require(
            row["id"] == key
            and row["fixture_sha256"] == fingerprint(body)
            and row["input_sha256"] == fingerprint(dict(body, stream=False))
            and row["reason"] == abstention(row),
            "Unverified negative result",
        )
    unwanted = sum(row["reason"] == "unwanted" for row in rows)
    incomplete = sum(row["reason"] == "incomplete" for row in rows)
    print(
        f"Negative controls: {unwanted} unwanted, {incomplete} incomplete / 30"
    )
    require(not unwanted and not incomplete, "Failed negative controls")


def regrade_cohorts(data, expected, inputs, negatives):
    """Show both outcomes without granting credit for a failed control."""
    errors = []
    try:
        grade(data, expected, inputs)
    except (KeyError, TypeError, ValueError) as exc:
        errors.append(str(exc))
    try:
        verify_negatives(data["negatives"], negatives)
    except (KeyError, TypeError, ValueError) as exc:
        errors.append(str(exc))
    require(not errors, " | ".join(errors))


def check(path):
    """Require an intact journal attempt and a matching pack identity."""
    path = path.resolve()
    require(
        path.parent.name == "attempts", "Specify a journal attempt directory"
    )
    study = path.parent.parent
    plan = study / "plan.json"
    spec = load(plan)
    status, digest = read_receipt(path, spec, sha(plan))
    if spec["workload"] == "mac16-bfcl-split-v1":
        from check_split_catalogs import audit

        report = audit(path)
        raise ValueError(
            f"Split diagnostic only. {report['score']['correct']}/{gate.COUNT} exact proposals, "
            f"{report['negative']['proposed']}/{report['negative']['count']} unwanted selections. "
            "Qualification requires a first product API call and separate 32K tasks."
        )
    require(
        status == "complete"
        and digest
        and spec["workload"] == "mac16-lts-first-call-v1",
        "Unqualified journal attempt",
    )
    receipt = load(path / "receipt.json")
    data = load(path / "cases.json")
    inputs = receipt["inputs_sha256"]
    require(
        data["host"] == receipt["hardware"]
        and inputs["engine"] == lts.BINARY_SHA
        and inputs["catalog"] == lts.CATALOG_SHA
        and inputs["gate"] == sha(Path(gate.__file__))
        and inputs["qualification"] == sha(Path(policy.__file__))
        and inputs.get("measure") != policy.LEGACY_MEASURE,
        "Mismatched LTS engine, weight catalog, host or rubric",
    )
    if "signed_engine" in spec["inputs"]:
        import measure_lts_tools
        from ci_performance_report import WEIGHTS
        from screen_split_catalogs import negatives

        require(
            inputs["measure"] == sha(Path(measure_lts_tools.__file__))
            and data["installer"] == spec["installer"]
            and data["installer"]["sha256"] == inputs["image"]
            and inputs["manifest"] == lts.MANIFEST_SHA
            and inputs["performance"] == data["performance_sha256"]
            and [inputs["first"], inputs["second"]] == list(WEIGHTS.values()),
            "Changed signed installer, collector or evidence",
        )
        return regrade_cohorts(data, gate.cohort(), inputs, list(negatives()))
    grade(data, gate.cohort(), inputs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("attempt", type=Path)
    try:
        check(parser.parse_args().attempt)
    except (ValueError, KeyError, TypeError, OSError) as exc:
        parser.exit(1, f"Tool qualification failed: {exc}\n")
