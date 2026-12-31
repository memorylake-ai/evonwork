"""Exchange synthetic Mac ledgers with approved Linux jobs, never PR code."""

import argparse
import json
import os
import re
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

from check_agent_32k import require

REPO = "memorylake-ai/evonwork"
OWNER = 818211
STEP = "Await fresh Mac inference"
BLOB = f"https://api.github.com/repos/{REPO}/git/blobs/"
WORKFLOWS = {
    f".github/workflows/{name}.yml"
    for name in ("quality", "website-evidence", "performance", "native")
}


def api(path, body=None):
    """Use the system GitHub CLI without forwarding credentials to the engine."""
    args = ["gh", "api", f"repos/{REPO}/{path}"]
    if body is not None:
        args.extend(["--method", "POST", "--input", "-"])
    return json.loads(
        subprocess.check_output(
            args, input=json.dumps(body).encode() if body else None, timeout=45
        )
    )


def context(run):
    """Separate reruns and simultaneous workflows at the same commit."""
    return f"mac-iq1/{run['id']}/{run['run_attempt']}"


def request(run):
    """Only dispatch in-progress jobs past their environment approval."""
    if run["status"] != "in_progress" or run["path"] not in WORKFLOWS:
        return False
    if run["repository"]["full_name"] != REPO or not re.fullmatch(
        "[a-f0-9]{40}", run["head_sha"]
    ):
        return False
    jobs = api(f"actions/runs/{run['id']}/attempts/{run['run_attempt']}/jobs")[
        "jobs"
    ]
    if not any(
        job["name"] == "performance-report / evidence"
        and job["status"] == "in_progress"
        and any(
            step["name"] == STEP and step["status"] == "in_progress"
            for step in job["steps"]
        )
        for job in jobs
    ):
        return False
    if (
        run["event"] == "push"
        and run["head_branch"] == "main"
        and run["head_repository"]["full_name"] == REPO
        and run["actor"]["id"] == run["triggering_actor"]["id"] == OWNER
    ):
        return True
    return any(
        a["user"]["id"] == OWNER
        and a["state"] == "approved"
        and any(e["name"] == "owner-approval" for e in a["environments"])
        for a in api(f"actions/runs/{run['id']}/approvals")
    )


def publish(run, data):
    """Link the public synthetic ledger to the exact run and attempt."""
    encoded = json.dumps(data, separators=(",", ":"), allow_nan=False)
    sha = api("git/blobs", dict(content=encoded, encoding="utf-8"))["sha"]
    api(
        f"statuses/{run['head_sha']}",
        dict(
            state="failure" if data["errors"] else "success",
            context=context(run),
            description="Live IQ1 · "
            + (", ".join(data["machines"]) or "no valid runs"),
            target_url=BLOB + sha,
        ),
    )


def fetch(run):
    """Read only owner-authored results, from this repository and job attempt."""
    import base64

    for row in api(f"commits/{run['head_sha']}/statuses?per_page=100"):
        if row["context"] != context(run) or row["creator"]["id"] != OWNER:
            continue
        url = row["target_url"] or ""
        require(
            re.fullmatch(re.escape(BLOB) + "[a-f0-9]{40}", url),
            "Incorrect ledger URL",
        )
        blob = api("git/blobs/" + url.split("/")[-1])
        data = json.loads(base64.b64decode(blob["content"]))
        require(
            data["run"] == context(run) and data["head"] == run["head_sha"],
            "Wrong job",
        )
        return data
    return None


def wait(output):
    """Wait on the hosted worker for a new ledger, failing closed on timeout."""
    run = api("actions/runs/" + os.environ["GITHUB_RUN_ID"])
    require(
        str(run["run_attempt"]) == os.environ["GITHUB_RUN_ATTEMPT"],
        "Stale attempt",
    )
    for _ in range(108):
        data = fetch(run)
        if data:
            require(
                data["started_at"] == run["run_started_at"],
                "Stale workflow start",
            )
            output.parent.mkdir(exist_ok=True, parents=True)
            output.write_text(json.dumps(data, indent=2) + "\n")
            return
        time.sleep(20)
    raise TimeoutError("No fresh Mac measurement for this run")


def verify(record, payload, run_id, attempt):
    """Regrade request fingerprints, runtime identity, timestamps and answers."""
    from ci_performance_report import grade, runtime_ids

    require(payload["run"] == f"mac-iq1/{run_id}/{attempt}", "Stale live run")
    seen = set()
    results = {}
    for role, ledger in payload["machines"].items():
        row = grade(record, role, ledger)
        require(
            seen.isdisjoint(runtime_ids(ledger))
            and datetime.fromisoformat(ledger["measured_at"])
            >= datetime.fromisoformat(payload["started_at"]),
            "Repeated or stale runtime",
        )
        seen.update(runtime_ids(ledger))
        results[role] = row
    return results


def measure(run, root, tag=""):
    """Retain each attempt, including invalid cases, outside the checkout."""
    from ci_performance_report import current_release, grade
    from live_mac_pair import measure_pair

    folder = root / context(run)
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / "result.json"
    if not path.exists():
        record = current_release()
        require(not tag or record["tag"] == tag, "Wrong staged release")
        data = dict(
            run=context(run),
            head=run["head_sha"],
            started_at=run["run_started_at"],
            machines={},
            errors=[],
        )
        for role, ledger in measure_pair(record, folder, root):
            if ledger is None:
                data["errors"].append(f"{role} measurement failed")
                continue
            try:
                grade(record, role, ledger)
            except Exception as exc:
                print("Invalid ledger", role, exc, flush=True)
                data["errors"].append(f"{role} grading failed")
            else:
                data["machines"][role] = ledger
        path.write_text(json.dumps(data, allow_nan=False))
    return path


def local(root, tag):
    """Run the same physical checks from a reviewed Mac checkout."""
    from ci_performance_report import ROOT, generate

    now = datetime.now(timezone.utc)
    job = dict(
        id="local-" + now.strftime("%Y%m%dT%H%M%S%fZ"),
        run_attempt=1,
        run_started_at=now.isoformat(),
        head_sha=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
        ).strip(),
    )
    os.environ.update(GITHUB_RUN_ID=job["id"], GITHUB_RUN_ATTEMPT="1")
    output = ROOT / ".build/live-performance-report"
    path = measure(job, root, tag)
    data = json.loads(path.read_bytes())
    data["cohort"] = [context(job)]
    output.mkdir(parents=True, exist_ok=True)
    live = output / "live.json"
    live.write_text(json.dumps(data, indent=2) + "\n")
    generate(output, tag, live=live)


def execute(runs, root):
    """Only ship validated synthetic cases for workflows still waiting."""
    path = measure(runs[0], root)
    for current in runs:
        live = api(f"actions/runs/{current['id']}")
        if (
            context(current) == context(live)
            and request(live)
            and not fetch(current)
        ):
            data = json.loads(path.read_bytes())
            data.update(
                run=context(current),
                started_at=current["run_started_at"],
                cohort=[context(r) for r in runs],
            )
            publish(current, data)
        dest = root / context(current)
        dest.mkdir(exist_ok=True, parents=True)
        (dest / "done").touch()


def poll(root):
    """Handle one approved workflow at a time from the pinned local installation."""
    runs = api("actions/runs?status=in_progress&per_page=30")["workflow_runs"]
    batch = []
    for run in reversed(runs):
        if not (root / context(run) / "done").exists() and request(run):
            if not batch or (
                run["event"] in ("push", "pull_request")
                and all(
                    run[k] == batch[0][k]
                    for k in ("event", "head_sha", "run_attempt", "head_branch")
                )
                and run["path"] != batch[0]["path"]
                and not (root / context(batch[0])).exists()
                and not (root / context(run)).exists()
            ):
                batch.append(run)
    if batch:
        execute(batch, root)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    parser.add_argument("--tag", default="")
    group.add_argument("--local", type=Path)
    group.add_argument("--poll", type=Path)
    group.add_argument("--wait", type=Path)
    args = parser.parse_args()
    if args.local:
        local(args.local.resolve(), args.tag)
    elif args.poll:
        poll(args.poll)
    else:
        wait(args.wait)
