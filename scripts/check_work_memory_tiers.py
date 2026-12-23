"""Confusable identifiers in the frozen local Work retrieval study."""

import json
import statistics
import tempfile
import time
from pathlib import Path

from check_work_memory import CASES, rss

from evoninfer.work_memory import Memory, get_chat, put, recall

TIERS = ("16GB", "32GB", "64GB", "96GB")


def run(folder):
    """Compare lexical overlap with local recall under hardware and project collisions."""
    base = rss()
    start = time.perf_counter()
    store = Memory(folder / "memory.db", folder, 16384)
    with store.connect() as db:
        for w in "AB":
            scope = "project/" + w
            get_chat(db, w, scope)
            for i in range(100):
                for tier in TIERS:
                    for text, _ in CASES[:-1]:
                        put(db, w, scope, f"{w} P{i:03} {tier} {text}")
    index_s = time.perf_counter() - start
    cases = [
        (f"A P{i:03} {tier} {text}", f"P{i:03} {tier} {q}")
        for i in (7, 52, 98)
        for tier in TIERS
        for text, q in CASES[:-1]
    ] + [CASES[-1]]
    results = {}
    for method in ("control", "candidate"):
        times = []
        rows = []
        for gold, q in cases:
            start = time.perf_counter_ns()
            with store.connect() as db:
                chat = get_chat(db, "A")
                if method == "control":
                    texts = db.execute(
                        "SELECT text FROM notes WHERE scope=? ORDER BY id",
                        (chat["scope"],),
                    )
                    scores = [
                        (sum(w in t.lower() for w in q.lower().split()), t)
                        for (t,) in texts
                    ]
                    found = [
                        text
                        for score, text in sorted(
                            scores, key=lambda item: -item[0]
                        )[:3]
                        if score
                    ]
                else:
                    found = [item["text"] for item in recall(db, chat, q, 512)]
            times.append(round((time.perf_counter_ns() - start) / 1e6, 4))
            rows.append(
                dict(
                    query=q,
                    first=bool(found and found[0] == gold),
                    hit=gold in found,
                    other=sum(
                        not gold or text.split()[:3] != gold.split()[:3]
                        for text in found
                    ),
                    returned=len(found),
                )
            )
        results[method] = dict(
            top1=sum(x["first"] for x in rows),
            hits=sum(x["hit"] for x in rows),
            foreign=sum(x["other"] for x in rows),
            unrelated=sum(x["returned"] - int(x["hit"]) for x in rows),
            p95=sorted(times)[57],
            median=statistics.median(times),
            ms=times,
            cases=rows,
        )
    print(
        json.dumps(
            dict(
                index_s=index_s, peak_delta_bytes=rss() - base, results=results
            ),
            ensure_ascii=False,
            indent=2,
        )
    )
    return (
        results["candidate"]["hits"] == 60
        and not results["candidate"]["foreign"]
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        raise SystemExit(0 if run(Path(folder)) else 1)
