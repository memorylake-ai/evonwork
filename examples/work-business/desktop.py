"""Run synthetic Office tasks through the actual installed Mac window in a disposable HOME."""

import argparse
import hashlib
import json
import os
import plistlib
import re
import select
import shutil
import subprocess
import tempfile
import time
import traceback
from contextlib import contextmanager
from pathlib import Path
from urllib.parse import urlsplit

from latency import checks, observe
from measure_release_site import mounted, serving, utc
from office import grade, prepare

from evoninfer import preferences
from evoninfer.store import Store


def checksum(path):
    """Hash the file without loading its contents into memory."""
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def save(name, data):
    """Atomically checkpoint one report."""
    tmp = out / (name + ".tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n")
    tmp.replace(out / name)


@contextmanager
def install(image):
    """Verify the DMG, copy its application to an isolated folder and eject."""
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp).resolve()
        app = directory / "Applications/EvonWork.app"
        app.parent.mkdir()
        volume = directory / "volume"
        volume.mkdir()
        with mounted(image, volume) as entry:
            subprocess.run(["ditto", entry.parents[2], app], check=True)
        subprocess.run(
            [
                "codesign",
                "--verify",
                "--deep",
                "--strict",
                "-R",
                '=anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio"',
                app,
            ],
            check=True,
        )
        subprocess.run(
            ["spctl", "--assess", "--type", "execute", app], check=True
        )
        yield app / "Contents/Resources/local-engine"


def ledger(home, engine):
    """Read the sole disposable session with the bundled decoder."""
    files = list(home.rglob("session.v4.jsonl.zstd"))
    if (
        len(files) != 1
        or files[0].is_symlink()
        or not files[0].resolve().is_relative_to(home.resolve())
    ):
        raise ValueError("Expected one Work session")
    raw = subprocess.check_output(
        [
            engine.parent / "harness/bin/node",
            "-e",
            "process.stdout.write(require('node:zlib').zstdDecompressSync(require('node:fs').readFileSync(process.argv[1])))",
            files[0],
        ],
        timeout=10,
    )
    return [json.loads(line) for line in raw.splitlines()]


def receipts(events, row):
    """Match each tool result to its turn, step, event and model ID."""
    calls = {}
    row["tools"] = []
    row["receipts"] = []
    for event in events:
        if event["type"] not in ("tool/call", "tool/result"):
            continue
        data = event["data"]
        prefix = (data["turn"], data["step"])
        if event["type"] == "tool/call":
            seq = event["seq"]
            if seq in calls or not data["callId"]:
                raise ValueError("Invalid call")
            calls[seq] = (*prefix, data["callId"])
            row["tools"].append(
                {"name": data["name"], "seq": seq, "time": event["time"]}
            )
        else:
            (seq,) = event["sourceEventSeqs"]
            message = data["message"]
            if seq >= event["seq"] or calls.pop(seq, None) != (
                *prefix,
                message["toolCallId"],
            ):
                raise ValueError("Unexpected tool receipt")
            row["receipts"].append(
                {
                    "seq": seq,
                    "time": event["time"],
                    "error": message.get("isError", False),
                }
            )
    if calls or not row["tools"] or any(x["error"] for x in row["receipts"]):
        row["completed"] = False


def step(home, k, t, row):
    """Launch a fresh native application and submit the exact task once."""

    folder = home / ".evoninfer/work/workspace"
    folder.parent.parent.mkdir(mode=0o700)
    shutil.copytree(root / k, folder)
    store = Store(home / ".evoninfer/workspace.sqlite3")
    url, key = con.credentials()
    prof = preferences.read(store)
    prof["profile"].update(
        port=urlsplit(url).port, context=65536, slots=1, total_mib=12288
    )
    preferences.save(store, prof)
    store.set("local_endpoint", url)
    store.set("workspace_guide_seen", True)
    (home / "tmp").mkdir()
    env = dict(
        PATH="/usr/bin:/bin:/usr/sbin:/sbin",
        USER=os.environ["USER"],
        HOME=str(home),
        TMPDIR=str(home / "tmp"),
        EVONINFER_HOME=str(home / ".evoninfer"),
        EVONINFER_API_KEY=key,
        HF_HUB_OFFLINE="1",
        LANG="en_US.UTF-8",
    )
    initial = {r["time"] for r in con.request("/nano/traces")["items"]}
    save(k + "-before.json", con.request("/nano/diagnostics")["agent_prefix"])
    start = time.monotonic()
    p = subprocess.Popen(
        [engine.parent.parent / "MacOS/evoninfer-desktop"],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        ax = subprocess.Popen(
            [
                helper,
                str(p.pid),
                str(engine.parent.parent / "MacOS/evoninfer-desktop"),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )

    except OSError:
        p.terminate()
        p.wait(timeout=8)
        raise

    def view(cmd=""):
        if p.poll() is not None:
            raise RuntimeError("App exited")
        ax.stdin.write(cmd + "\n")
        ax.stdin.flush()
        if not select.select([ax.stdout], [], [], 8)[0]:
            raise TimeoutError("Accessibility observer unresponsive")
        return json.loads(ax.stdout.readline())

    def close():
        for child in [ax, p]:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()

    try:
        while time.monotonic() - start < 45:
            ui = view()
            if (
                any(a[0] == "AXTextArea" for a in ui)
                and any("Standard mode" in a for a in ui)
                and any(
                    "Access mode, current: Workspace Write" in a for a in ui
                )
            ):
                break
            time.sleep(0.12)
        else:
            save(k + "-noeditor.json", ui)
            raise RuntimeError("no editor")
        row["launch_s"] = round(time.monotonic() - start, 3)
        view("type " + t["prompt"])
        time.sleep(0.35)
        before = view()
        if not any(
            a[0] == "AXTextArea" and a[3].strip() == t["prompt"] for a in before
        ):
            save(k + "-typing.json", before)
            raise RuntimeError("check typed prompt")
        row["attempts"] = 1
        sent = time.monotonic()
        row["submit_ms"] = time.time_ns() // 1000000
        view("submit")
        prev = None
        last = sent
        print(k, "editor", row["launch_s"], flush=True)
        with (out / (k + "-screen.jsonl")).open("w") as log:
            while True:
                ui = view()
                now = time.monotonic()
                seconds = round(now - sent, 3)
                row["max_gap_s"] = max(
                    row.get("max_gap_s", 0), round(now - last, 3)
                )
                last = now
                if ui != prev:
                    print(
                        json.dumps([seconds, ui], ensure_ascii=False),
                        file=log,
                        flush=True,
                    )
                    prev = ui
                buttons = {
                    x
                    for a in ui
                    if a[0] in ("AXButton", "AXCheckBox")
                    for x in a[1:]
                    if x
                }
                labels = {
                    x for a in ui if a[0] == "AXStaticText" for x in a[1:] if x
                }
                if t["output"] and (folder / t["output"]).is_file():
                    row.setdefault("file_seen_s", seconds)
                if buttons & {"Allow once", "Approve", "Deny", "Reject"}:
                    row["denied_actions"] = 1
                    break
                if "This turn failed" in labels:
                    break
                if any(
                    re.search(
                        "^(Good response|Bad response|Copy response|Copy answer|Thumbs up|Helpful|Like|Dislike|Good answer|Share turn)$",
                        b,
                        re.I,
                    )
                    for b in buttons
                ):
                    row["completed"] = True
                    break
                if seconds > 180:
                    break
                time.sleep(0.15)
        row["elapsed_s"] = seconds
        snap = view("snap")
        if snap and snap[-1][0] == "Window":
            subprocess.run(
                [
                    "screencapture",
                    "-x",
                    "-l",
                    snap[-1][1],
                    str(out / (k + ".png")),
                ],
                timeout=8,
            )
        time.sleep(0.5)
    finally:
        close()
        save(
            k + "-after.json", con.request("/nano/diagnostics")["agent_prefix"]
        )
        items = con.request("/nano/traces")["items"]
        row["requests"] = [
            {
                a: b
                for a, b in item.items()
                if a
                in {
                    "status",
                    "input_tokens",
                    "output_tokens",
                    "tool_count",
                    "finish",
                    "total_ms",
                }
                or (args.include_ttft and a == "first_event_ms")
            }
            for item in reversed(items)
            if item["time"] not in initial and item.get("stream")
        ]
    events = ledger(home, engine)
    receipts(events, row)
    row.update(
        observe(
            row,
            events,
            out / (k + "-screen.jsonl"),
            include_ttft=args.include_ttft,
        )
    )
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("invalid workspace")
    for entry in folder.iterdir():
        if (
            entry.is_symlink()
            or not entry.is_file()
            or entry.stat().st_nlink != 1
            or entry.stat().st_size > 10_000_000
        ):
            raise ValueError("unexpected entry")
    (root / k).rename(out / (k + "-original"))
    shutil.copytree(folder, root / k, symlinks=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["image", "weights", "output"]:
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument(
        "--include-ttft",
        action="store_true",
        help="Include first event and visible text checks for an eligible release",
    )
    args = parser.parse_args()
    if checksum(args.image) != args.sha256:
        raise SystemExit("DMG checksum mismatch")
    os.umask(0o077)
    out = args.output.resolve()
    out.mkdir(mode=0o700)
    root = out / "round"
    prepare(root)
    tasks = json.loads((root / "tasks.json").read_text())
    opts = ("--context", "65536", "--slots", "1", "--total-mib", "12288")
    boot = {}
    turns = {}
    with tempfile.TemporaryDirectory() as h, install(args.image) as engine:
        helper = Path(h) / "desktop-observer"
        subprocess.run(
            ["swiftc", Path(__file__).with_suffix(".swift"), "-o", helper],
            check=True,
        )
        info = plistlib.loads(
            (engine.parent.parent / "Info.plist").read_bytes()
        )
        save(
            "manifest.json",
            dict(
                sha256=args.sha256,
                build=info["CFBundleVersion"],
                source=info["EvonSourceCommit"],
                machine=subprocess.check_output(
                    ["sysctl", "-n", "machdep.cpu.brand_string"], text=True
                ).strip(),
                profile=opts,
                weights={
                    f.name: checksum(f) for f in args.weights.glob("*.gguf")
                },
                checked=utc(),
            ),
        )
        with serving(
            engine, args.weights.resolve(), Path(h), opts, startup=boot
        ) as con:
            save("startup.json", boot)
            con.request("/nano/tracing", "PUT", {"enabled": True})
            for k, t in tasks.items():
                print(utc(), k, flush=True)
                row = dict(
                    completed=False,
                    attempts=0,
                    denied_actions=0,
                    started=utc(),
                    answer="",
                )
                with tempfile.TemporaryDirectory() as sess:
                    try:
                        step(Path(sess).resolve(), k, t, row)
                    except Exception as e:
                        traceback.print_exc()
                        row.update(completed=False, error=type(e).__name__)
                row["checks"] = checks(row, bool(t["output"]))
                if not args.include_ttft:
                    for field in ("model_event", "progress"):
                        row["checks"].pop(field)
                    row["ttft"] = "deferred"
                turns[k] = row
                save("turns.json", turns)
                if row["attempts"] == 0:
                    break
    report = grade(root, turns)
    save("report.json", report)
    if not all(
        v["passed"] and all(turns[k]["checks"].values())
        for k, v in report.items()
    ):
        raise SystemExit(
            "Native turn or latency checks failed. See report.json and turns.json."
        )
    if not args.include_ttft:
        raise SystemExit(
            "Office workflow passed. TTFT deferred. Native Office review pending."
        )
    print("Pending separate native Office review.")
