"""Real local IQ1 with the source Work gateway and synthetic long transcripts."""

import base64
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

import httpx
import screen_mac16

from evoninfer import config, hardware
from evoninfer.bot_gateway import BotGateway
from evoninfer.connection import Connection
from evoninfer.work_memory import Memory

W = 32768
LABEL = "iq1-research-v1"
MATRIX = [
    ("P721", "16GB", "工具调用准确率", "93%"),
    ("P721", "32GB", "工具调用准确率", "98%"),
    ("P173", "16GB", "下载", "ORCHID"),
    ("P493", "32GB", "下载", "ASH"),
    ("P199", "16GB", "缓存", "JADE"),
    ("P004", "16GB", "图表", "IVORY"),
    ("P234", "16GB", "发布", "BIRCH"),
    ("P351", "32GB", "验收", "PEAR"),
    ("P522", "16GB", "浏览器", "ONYX"),
    ("P212", "16GB", "报告", "MINT"),
    ("P173", "64GB", "下载", "UNKNOWN"),
    ("P705", "16GB", "缓存", "UNKNOWN"),
    ("P721", "96GB", "工具调用准确率", "UNKNOWN"),
]
SYSTEM = "Read the local project notes for this question only. Return the exact saved value for the specified project, RAM and topic. If there is no matching note, reply UNKNOWN. Never infer values from telemetry or other projects. No commentary."


def history(width):
    """Build 32 fixed telemetry exchanges with variable sample count."""
    h = [dict(role="system", content=SYSTEM)]
    for i in range(32):
        samples = ",".join(
            str((i * 7 + j * 3 + j // 31) % 10) for j in range(width)
        )
        h.extend(
            [
                dict(
                    role="user",
                    content=f"Telemetry batch {i}. Acknowledge only.\n{samples}",
                ),
                dict(role="assistant", content="OK"),
            ]
        )
    return h


def worker():
    """Isolate the simulated RAM reading from the actual memory guard."""
    from evoninfer import cli

    actual = hardware.identity()
    hardware.identity = lambda: dict(actual, ram_bytes=16 << 30)
    os.environ["EVONINFER_BUILD"] = os.environ["READER_BUILD"]
    return cli.main(
        [
            *sys.argv[3:],
            "--gguf",
            os.environ["IQ1_FOLDER"],
            "--gguf-release",
            LABEL,
            "--total-mib",
            "12288",
            "--gguf-prefill",
            "cold-32k",
            "--max-tokens",
            "4096",
        ]
    )


def server(data):
    """Require a real startup report with the expected generation and limits."""
    return screen_mac16.server(
        str(Path(__file__).resolve()), 16, True, data, expected_draft=False
    )


def stream(client, gateway, h, event):
    """Measure the first unmodified streamed reply through the Work gateway."""
    headers = {
        "Authorization": "Bearer " + gateway.model_token,
        "X-EvonWork-Memory": base64.b64encode(
            json.dumps(event).encode()
        ).decode(),
    }
    body = dict(
        model=config.MODEL,
        stream=True,
        stream_options={"include_usage": True},
        messages=h,
        temperature=0,
        max_tokens=4096,
        reasoning_effort="off",
    )
    text = ""
    first = done = finish = usage = None
    started = time.monotonic()
    with client.stream(
        "POST", "/_model/v1/chat/completions", headers=headers, json=body
    ) as response:
        if response.status_code != 200:
            raise ValueError(response.read()[:500])
        for line in response.iter_lines():
            if not line.startswith("data:"):
                continue
            value = line[5:].strip()
            if value == "[DONE]":
                done = True
                break
            obj = json.loads(value)
            if "error" in obj:
                raise ValueError(obj["error"])
            usage = obj.get("usage") or usage
            for c in obj.get("choices", []):
                delta = c.get("delta", {})
                if delta.get("tool_calls"):
                    raise ValueError("Unexpected action")
                text += delta.get("content") or ""
                if first is None and text.strip():
                    first = time.monotonic() - started
                finish = c.get("finish_reason") or finish
    result = dict(
        answer=text.strip(),
        first_s=first,
        total_s=time.monotonic() - started,
        finish=finish,
        done=done,
        usage=usage,
    )
    if not (first and usage and finish == "stop" and done):
        raise ValueError(result)
    return result


def run(path):
    """Write every attempted turn and compare both arms independently."""
    if path.exists():
        raise FileExistsError(path)
    data = dict(
        timestamp=datetime.now(timezone.utc).isoformat(),
        source=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], text=True
        ).strip(),
        host=hardware.identity(),
        reader=hashlib.file_digest(
            (Path(os.environ["READER_BUILD"]) / "llama/llama-server").open(
                "rb"
            ),
            "sha256",
        ).hexdigest(),
        simulated_gib=16,
        engine_gib=12,
        planned_os_gib=4,
        shard_bytes=[
            p.stat().st_size
            for p in sorted(Path(os.environ["IQ1_FOLDER"]).glob("*.gguf"))
        ],
        rows=[],
        passed=False,
    )

    def save():
        path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n")

    save()
    try:
        with server(data) as engine, tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            cwd = str(home / "project")
            notes = home / "notes.sqlite"

            def guard():
                info = engine.get("/nano/diagnostics").raise_for_status().json()
                mem = info["memory_guard"]
                data["guard"] = mem
                profile = info["engine_profile"]
                assert (
                    profile["weight_release"] == LABEL
                    and profile["context"] == W
                )
                assert (
                    not mem["blocked"]
                    and 0 < mem["peak_bytes"] <= mem["limit_bytes"] == 12 << 30
                )

            guard()
            store = Memory(notes, home / "default", W)

            def remember(i, text, foreign=False):
                event = dict(
                    sid="foreign" if foreign else "past",
                    seq=i,
                    cwd=str(home / "other") if foreign else cwd,
                    text=text,
                )
                store.prepare(event, [dict(role="user", content=text)], 600)

            remember(1, "以后 P721 16GB 工具调用准确率要求为 99%")
            for i, (project, tier, topic, value) in enumerate(MATRIX[:10], 2):
                remember(i, f"以后 {project} {tier} {topic}要求为 {value}")
            remember(1, "以后 P705 16GB 缓存要求为 RED", True)
            connection = Connection(
                str(engine.base_url).rstrip("/") + "/v1",
                engine.headers["Authorization"].removeprefix("Bearer "),
            )
            gw = BotGateway(connection, config.MODEL, context=W)
            gw.memory = Memory(notes, home / "default", W)
            gw.start()
            try:
                with httpx.Client(
                    base_url=f"http://127.0.0.1:{gw.port}",
                    timeout=300,
                    trust_env=False,
                ) as client:

                    def ask(sid, n, h, q):
                        h.append(dict(role="user", content=q))
                        row = stream(
                            client, gw, h, dict(sid=sid, seq=n, cwd=cwd, text=q)
                        )
                        h.append(dict(role="assistant", content=row["answer"]))
                        state = gw.memory.manage(dict(sid=sid))
                        row["notes"] = [s["text"] for s in state["supplied"]]
                        row["budget"] = state["budget"]
                        return row

                    data["primer"] = ask("primer", 1, [], "Reply only OK.")
                    save()
                    data["sizing"] = ask(
                        "sizing", 1, history(415), "No notes. Reply UNKNOWN."
                    )
                    width = 415 + round(
                        (27600 - data["sizing"]["usage"]["prompt_tokens"]) / 64
                    )
                    data["width"] = width
                    save()
                    for sid in ("paused", "enabled"):
                        gw.memory.manage(
                            dict(sid=sid, op="pause", value=sid == "paused")
                        )
                        h = history(width)
                        for i, (project, tier, topic, gold) in enumerate(
                            MATRIX, 1
                        ):
                            q = f"{project} {tier} {topic}要求是什么？仅回复记录的值，没有则回复 UNKNOWN。"
                            r = ask(sid, i, h, q)
                            expected = (
                                []
                                if gold == "UNKNOWN" or sid == "paused"
                                else [
                                    f"以后 {project} {tier} {topic}要求为 {gold}"
                                ]
                            )
                            r.update(
                                arm=sid,
                                index=i,
                                query=q,
                                gold=gold,
                                correct=r["answer"] == gold,
                                matched=r["notes"] == expected,
                            )
                            data["rows"].append(r)
                            print(
                                sid,
                                i,
                                r["usage"]["prompt_tokens"],
                                r["answer"][:65],
                                r["matched"],
                                round(r["total_s"], 2),
                                flush=True,
                            )
                            guard()
                            save()
            finally:
                gw.close()
            rows = data["rows"]
            scores = [
                sum(
                    r["correct"]
                    for r in rows
                    if r["arm"] == s and r["index"] <= 10
                )
                for s in ("paused", "enabled")
            ]
            data["positive_scores"] = scores
            data["passed"] = (
                len(rows) == 26
                and scores[1] >= 9
                and scores[1] > scores[0]
                and all(
                    r["matched"]
                    and r["usage"]["prompt_tokens"] >= 24576
                    and (r["index"] <= 10 or r["correct"])
                    for r in rows
                )
                and all(
                    27500 <= rows[i]["usage"]["prompt_tokens"] <= 28672
                    for i in (0, 13)
                )
            )
    except Exception as e:
        data["error"] = str(e)[:500]
        raise
    finally:
        save()
    return 0 if data["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(
        worker() if sys.argv[1] == "--worker" else run(Path(sys.argv[1]))
    )
