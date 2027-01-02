# EvonWork iteration journal

Start with the newest UTC entry in this folder. Each entry links back to its
predecessor. Read its decision and next test before selecting work. Track one
user-visible problem per iteration. Include failed, reverted, and blocked
experiments. An idle check or observing somebody else's build needs no entry.

## How to decide

1. Identify a task on a 16 GiB Mac, the first point of failure, the cost to
   the user, and a constraint that must hold. Separate observations from guesses.
2. Compare the smallest viable change against doing nothing and a more complex
   option. State when the extra complexity would be justified.
3. Prioritize by affected tasks, severity, effort and confidence. Use measured
   frequency when available. A reproducible blocker can outrank a small speed
   improvement. Never assume an 80/20 split or infer adoption from test counts.
4. Before changing code, write down one primary outcome, baseline, success
   criterion and guardrails. Preserve permission, privacy, correctness and
   rollback. A record attempt still needs a separately committed
   [performance plan and ledger](../performance/README.md).
5. After verification, assess each principle separately. Use **Supported** with
   evidence, **Partial** with the gap, or **Violated** with a reason and a
   corrective test. One label cannot offset another. Do not invent a score.
6. State what to retain, revise or undo. Pick a next test that could change
   that conclusion. The next entry must report the result or explain a change
   of priority. Do independent work while dependencies are unavailable.

## When to change direction

Stop refining a tactic when the same failure repeats without a new
hypothesis, the gain falls within measurement noise or user tolerance,
or the remaining cost outweighs the likely benefit. Keep unresolved
release blockers visible. Move to a different mechanism or a higher-impact
task. Required verification still applies.

For a hard problem, diminishing returns or an architecture choice, check
the strongest relevant external baseline. Look for recent original papers
and reproducible implementations for algorithms, or a versioned standard
and its acceptance cases for interoperability. Reuse a prior review while
its assumptions hold. Never send private inputs to a public tester.

Use the existing Decision rule and Evidence sections. Cite the source
and version or date, explain what transfers to a 16 GiB Mac, and choose
the smallest comparison that could reject the idea. Match task, hardware,
quality and resource limits before claiming a lead. A published result
on another system is a hypothesis here. If measurements are unavailable,
record that limit and continue with an independent check.

## Check the claim

A new technique must address an observable failure, wait or unnecessary
step. Choose the simpler reliable solution when the user outcomes tie.

Start with the assumption that any model answer or completion claim could
be wrong. In the existing Results and Evidence sections, identify the
independent check that could disprove it. Recompute a value from source
data, reopen a saved file, or match a tool receipt to the requested action.
A second model agreeing cannot establish correctness.

For UI work pair each claimed state with a screenshot and underlying
data from that step. Inspect the image for contradictory labels, omissions
and obstructions even when the assertions pass. Keep sanitized captures
locally with the build and scenario, and record their hashes. A screenshot
can establish what was displayed. It cannot prove the answer was true or
that a side effect occurred. Leave missing or conflicting evidence unverified.

## Record format

Copy this into a new file named with the UTC completion time, for example
`20270102T043940Z-profile-switch.md`. Commit it with the change or in a
follow-up evidence commit on the same branch. Append corrections as new
entries. Do not edit historical observations to fit new gates.

```md
# Short user outcome

## Prior result
[Previous](previous-file.md) What happened to its next test, or why priorities changed.

## First principles
Partial — User task, observation, underlying constraint and remaining assumption.

## Occam
Partial — Smallest safe change, alternative rejected, tradeoff and revisit condition.

## Pareto
Partial — Why this problem first, relative impact, effort, confidence and deferred work.

## Decision rule
Baseline, proposed change, metric, threshold, failure conditions and stopping rule.

## Results
Before and after, units, sample sizes, per-device and per-scenario observations.
Write “Unmeasured” and the reason for missing data. Separate additional tests from improvements.

## Failures and limits
Attempts, skips, retries, regressions, uncertainty and what remains unqualified.

## Decision
Keep / Revise / Revert / Blocked — Scope, rationale and rollback condition.

## Next test
One question, reproducible setup, acceptance criterion and action on failure.

## Evidence
Source revision or tracked source link, build identity, commands and sanitized results.
```

## Measurement and checks

Measure the time to a usable result when authorized. For startup separate
opening, usable input, full workspace, queued send, first useful result and
completion. For Office work verify the actual saved document. Track memory
peak, swap, disk use and failures when relevant. Separate simulation, physical
16 GiB hardware, larger hosts, development artifacts and signed images.
Keep exact per-case data for release gates. Never pool retries, count an
ignored test as passed, or equate a passing fixture with customer success.
There is no installation or retention telemetry in this journal.

Run `make iteration-lint` before pushing. It checks structure and links.
PR quality checks also run `node scripts/iterations.mjs --base "$BASE"` with
the full base SHA. This detects edits to existing entries and requires at
least one new entry for changes under desktop, native or src/evoninfer.
Reviewers still check reasoning, coverage per iteration and evidence quality.

For the local Rust developer bundle, archive the full commit ID in `commit`,
the host SHA-256 in `dev-host.sha256`, and each attempt as a separate
`ew-*` log under the short commit ID. Preserve failed logs before retrying.
From the integration checkout, run the following commands with the actual
archive directory. Paste the output of the first as the entire Evidence
section. The second replays all captured evidence locally.

```sh
node scripts/iterations.mjs --capture ../rust-checks/11751e5
node scripts/iterations.mjs --verify-local ../rust-checks
```

The table contains hashes and counts only. Local logs remain private.
The source and host identify the final build, not preceding failed working
trees. Check format and completeness before accepting a result. “No test
totals” carries no pass credit. Other tasks can cite versioned tests, plans
and sanitized reports directly. Do not commit prompts, keys, documents,
machine identifiers, personal paths or raw user data.
