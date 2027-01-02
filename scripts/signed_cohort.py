"""Journal the fixed 200 + 30 first-call protocol on an enrolled Mac without Git."""

import os
from contextlib import chdir
from pathlib import Path

import measure_lts_tools
import perf_host
import perf_journal as journal
import screen_split_catalogs
import tool_accuracy
from check_agent_32k import require
from measure_mac_performance import check_idle

from evoninfer import hardware

INPUTS = {
    "controller": "source.json",
    "measure": "scripts/measure_lts_tools.py",
    "gate": "scripts/tool_accuracy.py",
    "qualification": "scripts/tool_qualification.py",
    "fixtures": "scripts/measure_mac_tools.py",
    "negative": "scripts/screen_split_catalogs.py",
    "questions": ".build/matrix-bfcl/BFCL_v4_multiple.json",
    "answers": ".build/matrix-bfcl/possible_answer/BFCL_v4_multiple.json",
    "irrelevance": ".build/matrix-bfcl/BFCL_v4_irrelevance.json",
    "image": "${EVON_IMAGE}",
    "engine": "${EVON_UPSTREAM}",
    "signed_engine": "${EVON_BUNDLE}/libexec/evonmaxinfer/evonmaxinfer-server",
    "catalog": "${EVON_BUNDLE}/libexec/evonmaxinfer/weights-catalog.json",
    "manifest": "${EVON_BUNDLE}/libexec/evonmaxinfer/weights-manifest.json",
    "first": "${EVON_WEIGHTS}/evon-00001-of-00002.gguf",
    "second": "${EVON_WEIGHTS}/evon-00002-of-00002.gguf",
    "performance": "${EVON_PERFORMANCE}",
    "audit": "scripts/check_tool_accuracy.py",
    "long_grader": "scripts/check_agent_32k.py",
    "negative_fixture": "scripts/screen_tool_abstention.py",
    "bfcl": "scripts/bfcl_holdout.py",
    "recorder": "scripts/signed_cohort.py",
}


def collect_once(root, installer, engine, image, weights):
    """Accept only a locally provisioned plan for this exact verified installer."""
    study = root / "study"
    plan = journal.read_plan(study, execution=True)
    require(
        plan.get("installer") == installer
        and plan["origin"] == "prospective"
        and plan["workload"] == "mac16-lts-first-call-v1"
        and plan["inputs"] == INPUTS
        and plan["command"] == ["iq1-tools", "{output}"],
        "Wrong installer or first-call plan",
    )
    if (study / "attempts").exists():
        raise ValueError("A first-call attempt already exists for this image")
    check_idle()
    with chdir(root):
        require(
            len(tool_accuracy.cohort()) == 200
            and len(list(screen_split_catalogs.negatives())) == 30,
            "Incomplete local benchmark data",
        )
        os.environ.update(
            EVON_IMAGE=str(image),
            EVON_BUNDLE=str(engine),
            EVON_WEIGHTS=str(weights),
            EVON_UPSTREAM=str(root / "server.audit"),
            EVON_PERFORMANCE=str(root / "performance.json"),
        )
        _run(study, plan, installer)


def _run(study, plan, installer):
    # Resolve script hashes from the installed collector. Never import or run
    # code from the data directory, the plan or an SSH command string.
    scripts = Path(__file__).resolve().parent
    bound = dict(plan)
    bound["inputs"] = {
        name: str(scripts / path.removeprefix("scripts/"))
        if path.startswith("scripts/")
        else path
        for name, path in plan["inputs"].items()
    }
    inputs = journal.snapshot(study.parent, bound)
    pins = journal.load(study.parent / "source.json")
    require(
        pins["commit"] == installer["source"]
        and all(
            pins["files"].get(path) == inputs[key]
            for key, path in INPUTS.items()
            if path.startswith("scripts/")
        ),
        "Collector scripts differ from the reviewed commit",
    )
    require(inputs["image"] == installer["sha256"], "Wrong image")
    attempts = study / "attempts"
    attempts.mkdir()
    attempt = attempts / "first"
    attempt.mkdir()
    output = attempt / "cases.json"
    receipt = attempt / "receipt.json"
    record = dict(
        status="running",
        started_at=journal.utc(),
        plan_sha256=journal.sha(study / "plan.json"),
        commit=installer["source"],
        untracked_source_sha256={},
        hardware=hardware.identity(),
        os_build=hardware.os_build(),
        command=plan["command"],
        inputs_sha256=inputs,
        conditions_before=hardware.sample(),
    )
    journal.save(receipt, record)
    try:
        before = perf_host.sample()
        measure_lts_tools.collect(output)
        record["command_cpu"] = perf_host.interval(before, perf_host.sample())
        data = journal.load(output)
        require(
            data["installer"] == installer
            and data["host"] == record["hardware"]
            and len(data["tools"]) == 200
            and len(data["negatives"]) == 30
            and journal.snapshot(study.parent, bound) == inputs
            and journal.sha(study / "plan.json") == record["plan_sha256"],
            "Changed inputs or incomplete cohort",
        )
        record["status"] = "complete"
    finally:
        if record["status"] != "complete":
            record["status"] = "failed"
        record.update(
            exit_code=int(record["status"] != "complete"),
            ended_at=journal.utc(),
            case_sha256=journal.sha(output) if output.exists() else None,
            conditions_after=hardware.sample(),
        )
        journal.save(receipt, record)
