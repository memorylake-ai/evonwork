# Offline Work memory evaluation plan

This is a development check of the local retrieval component. No inference,
installer, physical 16 GB result or public performance record is implied.

Freeze the cases below before implementation. Give each of two workspaces
the same labels, prefixed by its workspace name. Add 1,000 unrelated notes
per workspace ("Archive invoice N from 2024", N from 0 through 999).
Compare case-insensitive exact space-separated words and substring matching
(top three by overlap, ties by insertion order) with budgeted local retrieval.
Use a 16,384-token window, 4,096 reserved output and 512 bytes for notes.
Query the first workspace. Measure gold hit and empty negative, cross-scope
leaks, all 20 rounds of lookup wall time including first access, median and
p95, and process high-water RSS delta from before database creation. Include
index construction separately. Repeat with a nearly full request and require
no optional notes. Pass if all positive cases hit, the negative is empty,
there are zero foreign entries and no budget violations. Investigate p95
over 50 ms or incremental RSS over 300 MiB. Keep every attempt here.
Use separate functional tests for capture, corrections, replay and injection.

| Note | Query |
| --- | --- |
| 32K 首次预填充需要单独验收 | cold prefill latency |
| 工具调用准确率至少 93% | tool calling accuracy |
| MemoryLake-Agent-IQ1 用于小内存设备 | MemoryLake-Agent-IQ1 |
| 发布前检查签名安装包 | release signing |
| 权重下载需要断点续传 | 重新下载模型权重 |
| none | 今晚吃什么 |

## Confusable tier extension

A second study stresses shared words across models and memory tiers. Keep the
original control. For each of A and B, generate the Cartesian product of
16GB / 32GB / 64GB / 96GB, 100 projects (P000 to P099), and the five
original positive notes. Prefix each note with its workspace, project and
tier. Query A for P007, P052 and P098, every tier, every positive query,
prefixing each query with the same project and tier. Include the original
negative once. Keep 512 bytes for notes. Score exact top-one, gold in the
returned set, and number of unrelated notes from a different project code
or tier. Target 60/60 positive hits, no unintended tiers, projects or negative
matches. Keep median and p95 for one cold-to-warm pass and the same resource
investigation limits. This is synthetic identifier disambiguation, not a
language model or end-to-end task benchmark.

The first cross-tier pass missed seven positives and returned seven
out-of-scope identifiers within the same workspace. An identifier alone
could outrank the actual subject. Repeat the identical cases with typed
identifier conflicts, a joint identifier-plus-topic lookup and a penalty
for matches explained entirely by a device or project code. Keep the
same criteria. Monitor output is stored separately from timing samples.

## Decision and limits · 2026-12-24

Source component, Apple M2 Max, 96 GiB physical memory. No weights, engine,
VM or machine memory cap. The small context and 512-byte packing constraint
exercise the policy independently of hardware. The wrappers sample process
group CPU and combined process RSS plus all GPU memory for operational safety.
The component RSS column below is a different measure, the increase in Python
process high-water RSS from before database construction through both lookups.

| Run | Correct | Top one on positive tiers | Wrong tier or project | Lookup median / p95 (ms) | RSS delta (MiB) |
| --- | --- | --- | --- | --- | --- |
| [Initial](attempt-1.json) | 6/6 | — | 0 | 0.249 / 0.276 | 2.39 |
| [Tier baseline candidate](tiers-1.json) | 53/60 | 31/60 | 7 | 4.612 / 4.836 | 4.84 |
| [Typed identifiers](tiers-2.json) | 60/60 | 60/60 | 0 | 3.523 / 3.655 | 4.47 |
| [Repeat, source 44bbd17](repeat.json) | 6/6 | — | 0 | 0.316 / 0.573 | 2.86 |
| [Tier repeat, source 44bbd17](tiers-repeat.json) | 60/60 | 60/60 | 0 | 3.623 / 4.372 | 5.38 |
| [Corrections, source 129ea38](recheck-129ea38.json) | 6/6 | — | 0 | 0.300 / 0.406 | 3.08 |
| [Tier corrections, source 129ea38](tiers-129ea38.json) | 60/60 | 60/60 | 0 | 3.670 / 3.893 | 5.42 |
| [Edited topics, source 914fa8a](recheck-914fa8a.json) | 6/6 | — | 0 | 0.287 / 0.328 | 2.56 |
| [Tier recheck, source 914fa8a](tiers-914fa8a.json) | 60/60 | 60/60 | 0 | 3.558 / 3.746 | 5.14 |

The six-case check counts the empty negative. The tier denominator counts only
positive queries. The additional negative returned nothing in both final
checks. The tier control selected the correct first item on 24/60 cases and
included the target on 36/60. Its p95 was 3.873 ms on 44bbd17 and 2.943 ms
on 914fa8a. Accept the extra
lookup cost for better discrimination on these fixtures. Timing includes
opening SQLite, session lookup and retrieval. It excludes model work, UI
transport and generation. The two scripts run in independent Python processes.

Reproduce from the checkout with `PYTHONPATH=src python scripts/check_work_memory.py`
and `PYTHONPATH=src python scripts/check_work_memory_tiers.py`. No downloaded
models are needed. The stress data repeats five known concepts and uses
explicit identifiers. It was used to tune the ranker and cannot predict general
recall accuracy. Next test on consented held-out tasks with implicit project
references, more languages, cold file caches and a physical 16 GB Mac.
