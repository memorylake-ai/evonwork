"""Fixed Work checks in a test WebKit view. This does not measure native chrome."""

import json
import re
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.parse import urlsplit

from check_agent_32k import require
from ci_performance_report import WEIGHTS
from measure_mac_performance import check_idle
from measure_release_site import serving, utc
from perf_journal import save, sha

from evoninfer import hardware, preferences
from evoninfer.store import Store

HERE = Path(__file__).resolve().parent
OPTIONS = (
    "--context",
    "32768",
    "--slots",
    "1",
    "--total-mib",
    "12288",
    "--max-tokens",
    "4096",
    "--effort",
    "low",
)
PIN = "42878f854a1e3013ae7d9f83bc3fbdd7a0deac6383c00f7f6bb809a9de484d98"


def verify(row, entries):
    """Only count rendered answer text confirmed against the completed session."""
    ends = [
        e["data"]["reason"]["kind"] for e in entries if e["type"] == "turn/end"
    ]
    replies = [
        "".join(
            b["text"]
            for b in e["data"]["message"]["content"]
            if b["type"] == "text"
        ).strip()
        for e in entries
        if e["type"] == "assistant/message"
    ]
    require(
        ends == ["completed"]
        and len(replies) == 1
        and replies[0]
        and not any(e["type"] == "tool/call" for e in entries),
        "Unexpected activity",
    )
    text = row["answer"] = replies[0]

    def normalize(value):
        return re.sub(r"[\s*_`~]+", "", value)

    for duration, visible in row["view"]["samples"]:
        if any(
            normalize(t) and normalize(text).startswith(normalize(t))
            for t in visible
        ):
            row["first_visible_s"] = duration
            break
    full = row["task"] != 0
    correct = bool(
        "散射" in text and "蓝" in text
        if full
        else re.search("EvonBot|EvonWork", text, re.I)
        and "DeepSeek" not in text
    )
    if row["task"] == 2:
        correct = bool(
            re.search("盐|离子", text) and re.search("河|岩|矿物|蒸发", text)
        )
    if row["task"] == 3:
        correct = bool(
            re.search("less dense|lower density|less density", text, re.I)
        )
    correct = correct and not re.search(
        r"</?think>|<\|im_|</?tool_call>", text, re.I
    )
    row["correct"] = correct
    (req,) = row["requests"]
    row["passed"] = bool(
        correct
        and req["status"] == 200
        and req["finish"] == "stop"
        and req.get("tool_count", 0) == (40 if full else 0)
        and (not full or row["cache_delta"] > 0)
        and 0 < row.get("first_visible_s", 999) < 2
        and row["view"]["complete_s"] >= row["first_visible_s"]
    )


def session(engine, connection, home, row):
    """Drive a single fresh Work task through the signed desktop host."""
    url, key = connection.credentials()
    base = home / ".evoninfer"
    base.mkdir()
    (home / "tmp").mkdir()
    store = Store(base / "workspace.sqlite3")
    cfg = preferences.read(store)
    cfg["profile"].update(
        port=urlsplit(url).port, context=32768, slots=1, total_mib=12288
    )
    preferences.save(store, cfg)
    store.set("local_endpoint", url)
    store.set("workspace_guide_seen", True)
    env = dict(
        HOME=str(home),
        TMPDIR=str(home / "tmp"),
        PATH="/usr/bin:/bin:/usr/sbin:/sbin",
        LANG="en_US.UTF-8",
        USER="evonci",
        HF_HUB_OFFLINE="1",
    )
    node = engine.parent / "harness/bin/node"
    before = connection.request("/nano/diagnostics")["agent_prefix"]
    initial = {r["time"] for r in connection.request("/nano/traces")["items"]}
    row["swap_before"] = subprocess.check_output(
        ["/usr/sbin/sysctl", "-n", "vm.swapusage"], text=True
    ).strip()
    start = time.monotonic()
    with subprocess.Popen(
        [
            engine.parent / "evoninfer-client-host",
            "console",
            "--port",
            "0",
            "--api-url",
            url,
            "--desktop",
        ],
        env=dict(env, EVONINFER_API_KEY=key, EVONINFER_HOME=str(base)),
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    ) as child:
        try:
            import select

            require(
                select.select([child.stdout], [], [], 45)[0],
                "Client host timeout",
            )
            ticket = json.loads(child.stdout.readline())["launch_url"]
            row["host_s"] = time.monotonic() - start
            proc = subprocess.run(
                [node, HERE / "signed_work_webkit.cjs"],
                input=json.dumps(
                    dict(ticket=ticket, task=row["task"])
                ).encode(),
                env=env,
                cwd=home,
                capture_output=True,
                timeout=225,
            )
            row["view"] = json.loads(proc.stdout)
            require(proc.returncode == 0, "Work did not complete")
            time.sleep(0.6)
        finally:
            child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
    row["swap_after"] = subprocess.check_output(
        ["/usr/sbin/sysctl", "-n", "vm.swapusage"], text=True
    ).strip()
    after = connection.request("/nano/diagnostics")["agent_prefix"]
    row.update(
        before=before,
        after=after,
        cache_delta=after["cached_tokens_total"]
        - before["cached_tokens_total"],
    )
    row["requests"] = [
        {
            k: v
            for k, v in item.items()
            if k
            in (
                "stream",
                "first_event_ms",
                "input_tokens",
                "output_tokens",
                "tool_count",
                "status",
                "finish",
                "total_ms",
            )
        }
        for item in connection.request("/nano/traces")["items"]
        if item["time"] not in initial and "input_tokens" in item
    ]
    (log,) = base.rglob("session.v4.jsonl.zstd")
    data = subprocess.check_output(
        [
            node,
            "-e",
            "process.stdout.write(require('node:zlib').zstdDecompressSync(require('node:fs').readFileSync(process.argv[1])))",
            log,
        ],
        env=env,
        cwd=home,
        timeout=15,
    )
    row["session_sha256"] = sha(log)
    verify(row, [json.loads(x) for x in data.splitlines()])


def collect(record, engine, image, weights, output):
    """Record all eight observations and retain failed attempts."""
    require(record["sha256"] == PIN == sha(image), "Unexpected installer")
    require(
        record["source"] == "aeb035ba28df5a522de3222db7606296114da068"
        and record["tag"] == "v0.12.0",
        "Unexpected source",
    )
    check_idle()
    host = hardware.identity()
    require(
        host["chip"] == "Apple M1 Pro" and host["ram_bytes"] == 16 << 30,
        "Wrong device",
    )
    require(
        all(sha(weights / name) == value for name, value in WEIGHTS.items()),
        "Wrong IQ1 weights",
    )
    ledger = dict(
        installer=record,
        started=utc(),
        host=host,
        weights=WEIGHTS,
        renderer="signed desktop host in headless WebKit",
        options=OPTIONS,
        rows=[],
        boots=[],
        passed=False,
    )
    save(output, ledger)
    with tempfile.TemporaryDirectory() as root:
        home = Path(root)
        app = home / "Applications/EvonWork.app"
        app.parent.mkdir()
        subprocess.run(["ditto", engine.parents[2], app], check=True)
        subprocess.run(
            ["codesign", "--verify", "--strict", "--deep", app], check=True
        )
        installed = app / "Contents/Resources/local-engine"
        native = installed / "libexec/evonmaxinfer"
        ledger["engine"] = json.loads((native / "release.json").read_bytes())
        ledger["binary"] = sha(native / "evonmaxinfer-server")
        require(
            ledger["binary"]
            == "8bee4879767d8e200f123e09a074589c784082161eb01881b2a197b0047d8b37",
            "Wrong installed binary",
        )
        service = home / "service"
        service.mkdir()
        for phase in ("first", "restart"):
            boot = {}
            ledger["boots"].append(boot)
            try:
                with serving(
                    installed, weights, service, OPTIONS, startup=boot
                ) as connection:
                    connection.request(
                        "/nano/tracing", "PUT", {"enabled": True}
                    )
                    for task in (0, 1, 2, 3):
                        row = dict(
                            task=task, phase=phase, started=utc(), passed=False
                        )
                        ledger["rows"].append(row)
                        try:
                            with tempfile.TemporaryDirectory(
                                dir=home
                            ) as session_dir:
                                session(
                                    installed,
                                    connection,
                                    Path(session_dir),
                                    row,
                                )
                        except Exception as exc:
                            row["error"] = type(exc).__name__
                        save(output, ledger)
            finally:
                save(output, ledger)
        subprocess.run(
            ["codesign", "--verify", "--strict", "--deep", app], check=True
        )
    ledger["passed"] = len(ledger["rows"]) == 8 and all(
        row["passed"] for row in ledger["rows"]
    )
    ledger["ended"] = utc()
    save(output, ledger)
    require(ledger["passed"], "Work qualification failed")
