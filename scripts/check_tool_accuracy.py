"""Regrade a full local tool ledger before considering a 16 GiB weight pack."""

import tool_accuracy as gate
from check_agent_32k import require
from perf_journal import load, read_receipt, sha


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
    raise ValueError(
        "Use the paired LTS client qualification for this workload."
    )
