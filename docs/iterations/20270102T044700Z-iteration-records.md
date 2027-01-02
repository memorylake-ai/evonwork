# Preserve the evidence behind each client decision

## Prior result

The [switching iteration](20270102T043940Z-profile-switch.md) left a test
for verifying an already running engine. That test remains open. The owner
requested a durable decision process first so the next engineer can distinguish
verified behavior from pending qualification.

## First principles

Supported — A later decision requires the original user problem, baseline,
attempts, uncertainty and an observable acceptance rule. A success count
alone cannot reveal a failed first run. One of three archived rounds
contained such a failure.

## Occam

Supported — Store reviewable Markdown next to the code and reuse the local
log archive. A dependency-free Node checker uses existing development
tooling. No additional service, app telemetry or runtime component is needed.
Consider an index only if finding prior decisions becomes a measured problem.

## Pareto

Partial — Start with the three rounds that have source IDs, host digests
and local logs. Cover download, startup and switching before reconstructing
older history with weaker provenance. No evidence establishes their share
of real user incidents.

## Decision rule

Accept when three archived rounds match their digests and totals, the failed
attempt remains visible, and an isolated Git fixture rejects a missing record
and history rewrites while allowing an appended record. A changed archived
log must fail local verification.

## Results

Before this change, zero of those three rounds had an entry in this journal.
All 3/3 now have linked entries. Five checker tests passed. Four isolated
checks gave the expected outcomes, including rejection of a changed log.
No app code changed. Elapsed time to a correct user result remains unmeasured.

## Failures and limits

The first parser rejected the TAP field “0 todo” as an unfinished note.
Restricting that check to line starts and adding a regression fixed the issue.
An initial temporary checkout command was rejected before execution. A
new isolated checkout without the cleanup command passed. Hosted CI was
not run. A PR check can enforce an added entry but cannot establish that
the reasoning is sound or that every experiment was disclosed.

## Decision

Keep. Use the local digest check wherever the archived logs exist. Inspect
the actual narrative and tests during review. Flag missing data rather than
approximating a product outcome from test duration.

## Next test

Return to the deferred live-engine verification path using a local reader
fixture. Require an unchanged PID, a fresh receipt, rejection of a stale
runtime, and an accurate report after reopening the console. Do not start
a real model during migration.

## Evidence

Run `make iteration-lint` and `node scripts/iterations.mjs --verify-local ../rust-checks`.
See the [checker tests](../../scripts/iterations.test.mjs) and the three
preceding log manifests. The temporary Git checkout contained a baseline,
an unrecorded client edit, a new entry and an edit to a historical entry.
