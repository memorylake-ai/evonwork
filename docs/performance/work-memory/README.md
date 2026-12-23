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
