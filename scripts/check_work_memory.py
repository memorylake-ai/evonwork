"""Run only the frozen component study in docs/performance/work-memory."""

import json
import resource
import statistics
import sys
import tempfile
import time
from pathlib import Path

from evoninfer.work_memory import (
    PREFIX,
    Memory,
    allowance,
    get_chat,
    line,
    put,
    recall,
)

CASES = [
    ("32K 首次预填充需要单独验收", "cold prefill latency"),
    ("工具调用准确率至少 93%", "tool calling accuracy"),
    ("MemoryLake-Agent-IQ1 用于小内存设备", "MemoryLake-Agent-IQ1"),
    ("发布前检查签名安装包", "release signing"),
    ("权重下载需要断点续传", "重新下载模型权重"),
    (None, "今晚吃什么"),
]


def rss():
    """Return high-water resident bytes on Linux and macOS."""
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss * (
        1 if sys.platform == "darwin" else 1024
    )


def run(path):
    """Replay the fixed bilingual local component cases."""
    base = rss()
    start = time.perf_counter()
    store = Memory(path, path.parent, 16384)
    with store.connect() as db:
        for workspace in ("A", "B"):
            scope = "project/" + workspace
            get_chat(db, workspace, scope)
            for text, _ in CASES[:-1]:
                put(db, workspace, scope, workspace + " " + text)
            for i in range(1000):
                put(
                    db,
                    workspace,
                    scope,
                    f"{workspace} Archive invoice {i} from 2024",
                )
    elapsed = time.perf_counter() - start

    def control(db, chat, q):
        rows = db.execute(
            "SELECT text FROM notes WHERE scope=? ORDER BY id", (chat["scope"],)
        )
        scores = [
            (sum(w in row[0].lower() for w in q.lower().split()), row[0])
            for row in rows
        ]
        return [
            t
            for score, t in sorted(scores, key=lambda pair: -pair[0])[:3]
            if score
        ]

    def candidate(db, chat, q):
        items = recall(db, chat, q, 512)
        if items:
            assert len((PREFIX + "".join(map(line, items))).encode()) <= 512
        return [item["text"] for item in items]

    results = {}
    for fn in (control, candidate):
        times = []
        answers = []
        for round_no in range(20):
            for gold, query in CASES:
                start = time.perf_counter_ns()
                with store.connect() as db:
                    chat = get_chat(db, "A")
                    found = fn(db, chat, query)
                times.append(round((time.perf_counter_ns() - start) / 1e6, 4))
                if round_no == 0:
                    answers.append(found)
                assert all(t.startswith("A ") for t in found)
                assert answers[CASES.index((gold, query))] == found
        hits = sum(
            ("A " + gold in items if gold else not items)
            for (gold, _), items in zip(CASES, answers, strict=True)
        )
        results[fn.__name__] = dict(
            hits=hits,
            answers=answers,
            ms=times,
            median=statistics.median(times),
            p95=sorted(times)[113],
        )
    with store.connect() as db:
        budget = allowance(16384, 4096, b"x" * 24576)
        assert not recall(db, get_chat(db, "A"), "cold prefill latency", budget)
    delta = rss() - base
    print(
        json.dumps(
            dict(index_s=elapsed, peak_delta_bytes=delta, results=results),
            ensure_ascii=False,
            indent=2,
        )
    )
    return (
        results["candidate"]["hits"] == len(CASES)
        and results["candidate"]["p95"] <= 50
        and delta <= 300 * 1024**2
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        sys.exit(0 if run(Path(folder) / "memory.db") else 1)
