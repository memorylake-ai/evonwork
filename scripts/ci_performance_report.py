"""Regrade current Mac streams separately from previously signed evidence."""

import argparse
import json
import os
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

import mac_pair
from agent_32k_cases import KINDS
from check_agent_32k import require, validate_case
from ci_cases import COLD_LIMIT_S, validate_primer, warm
from release_qualification import receipt_files, sha256, version
from site_evidence import PUBLIC, ROOT, current_release

from evoninfer.frozen_pack import EXPERT, FIRST, NGRAM, SECOND

STUDY = ROOT / "docs/performance/experiments/mac16-adaptive-release44"
AUDIT = "7ed4239399b7e141950ff28a50c04e32856ce0acf6246ab820fd11b56ba1d480"
LIMIT = 12 << 30
PROFILE = dict(
    weight_release="iq1-research-v1",
    context=32768,
    slots=1,
    max_tokens=4096,
    engine_limit_bytes=LIMIT,
    dflash=False,
)
WEIGHTS = {FIRST: EXPERT[1], SECOND: NGRAM[1]}


# Unpublished 0.12 builds shared a tag. Keep their original timing policies
# when an archived receipt is replayed. This never authorizes promotion.
ARCHIVED_COLD_LIMITS = {
    "1d890d5d00a3f272dd7e29a1b69d597ade4afd28eab58f4b50dd72ad36606748": (
        44,
        44,
    ),
    "67dc2d1c243aa342f211d905256755c4029b260da8606557ddfc8868574f144b": (
        44,
        44,
    ),
    "d3aac42fa6c362d19be587d98f4bf538bf3dbd2a928b21a38a1d91815304d045": (
        86,
        44,
    ),
}


def cold_limit_s(tag, role, digest=None):
    """Apply the physical host limit independently to each finished SSE action."""
    if version(tag)[:2] < (0, 12):
        return COLD_LIMIT_S
    m1, m2 = ARCHIVED_COLD_LIMITS.get(digest, (100.0, 50.0))
    return {"m1-pro-16": m1, "m2-max-96": m2}[role]


def runtime_ids(data):
    """Bind both serial LTS processes to a single physical Mac."""
    ids = {data["runtime_id"]}
    if version(data["tag"])[:2] >= (0, 12):
        other = data["warm_runtime"]["runtime_id"]
        require(
            re.fullmatch("[0-9a-f]{32}", other) and other not in ids,
            "Expected isolated continuation runtime",
        )
        ids.add(other)
    return ids


def checked_peak(runtime):
    """Reject a blocked or misconfigured process before comparing peaks."""
    guard = runtime["guard"]
    require(
        runtime["profile"] == PROFILE
        and guard["blocked"] is False
        and type(guard["peak_bytes"]) is int
        and 0 < guard["peak_bytes"] <= guard["limit_bytes"] == LIMIT,
        "Invalid memory guard or runtime profile",
    )
    return guard["peak_bytes"]


def grade(record, role, data):
    """Reject substituted machines, builds, profiles, bad streams and cache misses."""
    require(
        data["schema"] == 1
        and all(data[k] == record[k] for k in ("tag", "source", "sha256")),
        "Different release identity",
    )
    host = data["host"]
    fields = ("chip", "ram_bytes", "model", "macos", "build")
    observed = mac_pair.parse(
        role, ["\t".join(str(host[k]) for k in fields)], []
    )
    require(
        host == observed
        and data["virtual_mac"] is False
        and "simulated_ram" not in data,
        "Physical Mac evidence required",
    )
    require(
        data["profile"] == PROFILE
        and data["weights"] == WEIGHTS
        and "error" not in data,
        "Different configuration or failed measurement",
    )
    stamp = datetime.fromisoformat(data["measured_at"])
    end = datetime.fromisoformat(data["completed_at"])
    require(
        re.fullmatch("[0-9a-f]{32}", data["runtime_id"])
        and stamp.tzinfo is not None
        and end.tzinfo is not None
        and stamp < end <= datetime.now(timezone.utc),
        "Invalid measurement date",
    )
    peak = checked_peak(data)
    for mode in ("cold", "warm"):
        require(
            tuple(c["kind"] for c in data[mode]) == KINDS,
            "Missing or duplicate workload",
        )
    validate_primer(data, data["cold"])
    if len(runtime_ids(data)) == 2:
        other = data["warm_runtime"]
        validate_primer(other, data["warm"])
        require(
            data["cold"][-1]["request_started"] < other["primer_finished"],
            "Out-of-order continuation primer",
        )
        peak = max(peak, checked_peak(other))
    limit = cold_limit_s(record["tag"], role, record["sha256"])
    rows = {}
    for case, follow in zip(data["cold"], data["warm"], strict=True):
        first = case["calls"][0]
        cold = validate_case(case)["first_s"]
        delta = warm(follow, tag=record["tag"])
        require(
            0 < first["prefill_s"] <= cold < 600 and delta["wall_s"] < 600,
            "Invalid request timing",
        )
        rows[case["kind"]] = dict(
            cold_s=cold,
            prompt=first["prompt"],
            ttft_s=first["first_visible_s"],
            prefill_s=first["prefill_s"],
            increment=delta,
            cold_limit_s=limit,
            within_target=cold <= limit and delta["output_per_s"] > 30,
        )
    return dict(
        host=observed,
        measured_at=stamp.isoformat(),
        peak_bytes=peak,
        cases=rows,
    )


def collect(report, record, public=PUBLIC):
    """Retain independent errors and partial coverage even if one ledger is broken."""
    report["release"] = {k: record[k] for k in ("tag", "source", "sha256")}
    report["profile"] = PROFILE
    smoke = record.get("paged_model")
    if smoke:
        report["smoke"] = dict(
            measured_at=smoke["measured_at"],
            host=smoke["host"],
            variant=smoke["variant"],
            context=smoke["context"],
            limit_bytes=smoke["budget_bytes"],
            ttft_ms=smoke["result"]["ttft_ms"],
            peak_bytes=smoke["result"]["peak_bytes"],
        )
    runtimes = set()
    files = receipt_files(record)
    for role in mac_pair.HOSTS:
        key = f"{role}_performance_sha256"
        if key not in files:
            require(
                version(record["tag"]) <= version("v0.11.1"),
                "Missing physical Mac requirement",
            )
            continue
        try:
            path = public / files[key]
            data = json.loads(path.read_bytes())
            row = grade(record, role, data)
            ids = runtime_ids(data)
            require(runtimes.isdisjoint(ids), "Duplicate engine")
            runtimes.update(ids)
            report["machines"][role] = dict(
                **row, path=files[key], ledger_sha256=sha256(path)
            )
        except (
            OSError,
            KeyError,
            IndexError,
            ValueError,
            TypeError,
            OverflowError,
        ) as exc:
            print(f"{role}: {exc}", file=sys.stderr)
            report["errors"].append(
                f"{role}: {type(exc).__name__}, check {files[key]}"
            )
    path = STUDY / "audit.json"
    require(sha256(path) == AUDIT, "Historical audit changed")
    report["historical_source"] = dict(
        path=str(path.relative_to(ROOT)),
        sha256=AUDIT,
        **json.loads(path.read_bytes()),
    )


def check_targets(report, tag, source):
    """Keep both machines and all valid measurements even on a release miss."""
    if version(tag)[:2] < (0, 12):
        return
    for role, row in report["machines"].items():
        for kind, case in row["cases"].items():
            if not case["within_target"]:
                report["errors"].append(
                    f"{source} {role} {kind} missed target. "
                    f"Cold {case['cold_s']} s (≤{case['cold_limit_s']:g} s), "
                    f"1K {case['increment']['output_per_s']} output tok/s (>30)."
                )


def markdown(report):
    """Show the measured build next to every figure. Never pool the two Macs."""
    release = report.get("release")
    lines = [
        "## Mac performance · " + report["status"],
        f"Run {report['run']} · attempt {report['attempt']} · checkout {report['checkout']}",
        "",
        (
            "Fresh physical Mac run on the named signed installer. CI checkout and measured engine are listed separately."
            if report.get("machines") and "live" in report
            else "No verified live measurements in this report."
        ),
    ]
    if report.get("live"):
        lines.extend(
            ["", "Active jobs · " + ", ".join(report["live"]["cohort"])]
        )
        if "m1-pro-16" not in report["machines"]:
            lines.append(
                "M1 Pro has no fresh result. Two-Mac release qualification remains incomplete."
            )
    if report.get("distribution_dmg"):
        lines.extend(
            [
                "",
                f"Distribution check only · requested DMG {report['distribution_dmg']}. Performance evidence below applies only to its named installer.",
            ]
        )
    if release:
        lines.extend(
            [
                "",
                f"**Signed installer {release['tag']}** · source {release['source']}",
                "",
                f"DMG SHA-256 {release['sha256']}",
            ]
        )
    lines.extend(
        [
            "",
            "MemoryLake-Agent-IQ1 · 32K window · 12 GiB engine · one slot",
            "",
            "| Physical Mac | Measured UTC | Task | Input | Cold action | First visible | 1K output tok/s | Peak GiB | Target |",
            "|---|---|---|---:|---:|---:|---:|---:|---|",
        ]
    )
    for role, (chip, ram) in mac_pair.HOSTS.items():
        label = f"{chip} {ram >> 30} GiB"
        row = report["machines"].get(role)
        if not row:
            lines.append(
                f"| {label} | No verified measurement | — | — | — | — | — | — | — |"
            )
            continue
        date = datetime.fromisoformat(row["measured_at"]).astimezone(
            timezone.utc
        )
        for kind, case in row["cases"].items():
            lines.append(
                f"| {label} | {date:%Y-%m-%d %H:%M} | {kind} | {case['prompt']} | {case['cold_s']:.3f} s / ≤{case['cold_limit_s']:g} s | {case['ttft_s']:.3f} s | {case['increment']['output_per_s']:.2f} | {row['peak_bytes'] / 2**30:.2f} | {'Met' if case['within_target'] else 'Miss'} |"
            )
    lines.extend(
        [
            "",
            "Cold action / limit after warmup with zero cache hits. Each task is graded before rounding. Increment >30 output tok/s including 1,024 new input tokens. Only graded streams count. One sample per task, no accuracy estimate.",
        ]
    )
    if s := report.get("smoke"):
        lines.extend(
            [
                "",
                "### Signed installer · short usability check",
                f"{s['measured_at'][:10]} · {s['host']['chip']} {s['host']['ram_bytes'] >> 30} GiB · {s['limit_bytes'] / 2**30:g} GiB cap · {s['variant']} · {s['context']} context · {s['ttft_ms']} ms to first token · {s['peak_bytes'] / 2**30:.2f} GiB peak.",
            ]
        )
    if study := report.get("historical_source"):
        lines.extend(
            [
                "",
                "### Historical source build · 2026-12-20 · M2 Max with simulated 16 GiB",
                "12 GiB engine · independent launches · excluded from installer qualification.",
                "",
                "| Attempt | Agent cold s | Code cold s | Agent 1K tok/s | Code 1K tok/s | Peak GiB | Targets |",
                "|---|---:|---:|---:|---:|---:|---|",
            ]
        )
        for r in study["observations"]:
            lines.append(
                f"| {r['attempt']} | {r['cold_s']['agent']:.3f} | {r['cold_s']['code']:.3f} | {r['output_per_s']['agent']:.2f} | {r['output_per_s']['code']:.2f} | {r['peak_bytes'] / 2**30:.2f} | {'Met' if r['cold_pass'] and r['increment_pass'] else 'Miss'} |"
            )
        lines.extend(["", study["path"]])
    if report["errors"]:
        lines.extend(
            [
                "",
                "### Blocking evidence errors",
                *["- " + s for s in report["errors"]],
            ]
        )
    return "\n".join(lines) + "\n"


def generate(output, tag="", digest="", upstream_failed=False, live=None):
    """Write both reports before failing the job, including for missing evidence."""
    report = dict(
        schema=1,
        run=os.getenv("GITHUB_RUN_ID", "local"),
        attempt=os.getenv("GITHUB_RUN_ATTEMPT", "1"),
        generated_at=datetime.now(timezone.utc).isoformat(),
        machines={},
        errors=[],
    )
    report["checkout"] = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
    ).strip()
    if upstream_failed:
        report["errors"].append("Release evidence restoration failed")
    try:
        record = current_release()
        require(not tag or record["tag"] == tag, "Different release tag")
        if digest:
            require(
                re.fullmatch("[0-9a-f]{64}", digest), "Invalid draft digest"
            )
            report["distribution_dmg"] = digest
        collect(report, record)
        check_targets(report, record["tag"], "Installer")
        if live is not None:
            import live_ci

            report["installer_machines"] = report.pop("machines")
            report["machines"] = {}
            payload = json.loads(live.read_bytes())
            results = live_ci.verify(
                record, payload, report["run"], report["attempt"]
            )
            report["live"] = dict(
                cohort=payload["cohort"],
                head=payload["head"],
                ledger_sha256=sha256(live),
            )
            report["machines"] = results
            check_targets(report, record["tag"], "Live")
            report["errors"].extend(payload["errors"])
            require("m2-max-96" in results, "Missing live M2 Max")
            if tag or digest:
                require(
                    results.keys() == mac_pair.HOSTS.keys(),
                    "Both physical Macs required for CD",
                )
                require(
                    not digest or digest == record["sha256"],
                    "Wrong distribution image",
                )

    except Exception as exc:
        print(f"Evidence check failed: {exc}", file=sys.stderr)
        report["errors"].append(
            f"Cannot validate release or reference ({type(exc).__name__}). See job log."
        )
    report["status"] = (
        "BLOCKED"
        if report["errors"]
        else "Verified pair"
        if report["machines"].keys() == mac_pair.HOSTS.keys()
        else "Historical evidence only"
    )
    if live is not None and not report["errors"]:
        report["status"] = (
            "Live · paired"
            if len(report["machines"]) == 2
            else "Live · M2 Max only"
        )
    if live is None and report.get("distribution_dmg") and not report["errors"]:
        report["status"] = "Distribution check · reference only"
    output.mkdir(parents=True, exist_ok=True)
    (output / "performance.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    text = markdown(report)
    (output / "performance.md").write_text(text)
    print(text)
    if summary := os.getenv("GITHUB_STEP_SUMMARY"):
        with open(summary, "a") as file:
            file.write(text)
    if report["errors"]:
        raise ValueError(
            "Performance evidence is missing or invalid, or a release target was missed"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output", type=Path, default=ROOT / ".build/performance-report"
    )
    parser.add_argument("--tag", default=os.getenv("REPORT_TAG", ""))
    parser.add_argument("--sha256", default=os.getenv("REPORT_SHA256", ""))
    parser.add_argument("--live", type=Path)
    args = parser.parse_args()
    generate(
        args.output,
        args.tag,
        args.sha256,
        os.getenv("RESTORE_STATUS") == "failure",
        args.live,
    )
