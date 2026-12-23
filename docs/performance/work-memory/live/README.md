# AX-02 · Long conversation memory release check

Frozen before the first inference request on 2026-12-24. This is a source
feature acceptance study, independent of CI-ticket, BFCL, 32K Agent/Code
and signed-installer measurements. No throughput record is sought.

Use the existing signed IQ1 research v1 shards (verified by the reader on
admission), Qwen4-35B-A3B, one local conversation, no draft, 32,768 window,
4,096 reserved reply, temperature zero, reasoning off. Simulate 16 GiB in
the isolated service on the 96 GiB M2 Max. Enforce the real 12 GiB engine
guard and reserve 4 GiB in planning. Neither the OS nor SSD cache is limited
to a physical 16 GiB machine. Collect peak RSS, guard charge, and both
shard sizes. Never touch a user's session, library or service.

Freeze the driver, prompts and answer key in scripts/check_memory_dialogue.py
before running. Replay 32 synthetic telemetry exchanges then append each
actual streamed question and answer. Use independent projects, conflicting
tiers, an explicit correction, and unrelated questions. The original user
preferences are captured through Memory.prepare and persisted locally,
outside the replayed history. Reopen the library. The control pauses memory
with the same initial history and questions. The treatment enables the normal
Work gateway. No tool execution or rewriting. Grade first responses exactly
after stripping whitespace. Record failures, completion, prompt and output
tokens, cache usage if provided, first visible text and complete latency.
One unscored primer and one unscored context sizing request are permitted.
Aim at 27,500–28,672 input tokens initially. Calibrate a deterministic final
excerpt size from actual usage if necessary. Each arm grows independently.
Do not present these timings as speedups. A shared worker can favor later requests.

Require 10/10 target notes supplied, at least 9/10 exact positive replies
and improvement over paused, all three unknowns correct, no foreign, stale
or wrong-tier notes, no model errors and no guard rejection. All graded
requests must reach 24K prompt tokens or more. Independently check ordinary
Work UI compaction with real inference and recall after summarization.
Preserve every attempt. A failed version requires a documented diagnosis
and a fresh complete pass before release. Do not pool attempts or relax
a failed criterion. Separate all source observations from signed DMG gates.

## Attempt 01 · 285cff6

[Startup rejection](01-startup.json). The private answer and tool probe
passed, but explicit signed IQ1 reported partial. Setup collected the list
of verified snapshots before the first lazy reader admission. Keep the
rejection. Record evidence on the specific worker only after both digests
and mappings pass. Check the live process and matching release after the
probe. Do not change the pass requirement. Repeat both arms unchanged.

## Attempt 02 · ed8afa1

[Startup rejection](02-catalog.json). The report looked up the signed
release ID in the stock snapshot table and stopped with a missing key.
Resolve its pinned revision from the signed catalog instead. Never use
the stock revision for tuned weights. Keep all cases and gates unchanged.

## Attempt 03 · ec614a6

[First complete replay](03-after-question.json). All requested notes were
supplied, yet only 2/10 first answers matched. Eight abstentions followed
correct retrieval. Paused scored 0/10. Both arms abstained on all three
unknowns. Reject the presentation. This is an association, not causal proof.
Next place the same quoted evidence before the current question with clear
boundaries so earlier replies and boilerplate do not end the prompt. Keep
scope, trust, budget, grading, order and service protocol fixed. Record
the full paired replay again. Independently, the UI check must supply the
release receipt only once, then feed repository excerpts from the existing
Work pressure fixture until automatic compaction and require a matching
memory reference plus the exact visible value after compaction.

## Attempts 04 and 05 · 3868f9a

[Question last](04-before-question.json) passed the replay gate. All ten
notes reached the model, all ten values were exact versus zero with memory
paused. Both arms abstained correctly three times. Small synthetic sample,
one source run, same worker. The first treatment request took 47.81 s
including long prefill and the other twelve took 0.21–0.68 s for very
short answers with a shared prefix. These are different workloads.

[UI pressure](05-ui-zero-budget.json) failed despite an exact visible reply
after two automatic summaries. All five note budgets were zero. The retained
history or summary may have supplied the answer. The estimate based on two
bytes per token overcharges verbose Work tool definitions and English text.
After folding, try up to 384 optional bytes on the local engine when a
four-byte estimate still leaves space. Keep reply reservation and retry
without notes only on typed pre-generation overflow. Repeat both trials
unchanged and require evidence of a supplied note as well as the answer.

## Attempts 06 and 07 · a60bf69 · 2026-12-23 UTC

[Work UI](06-ui-pressure.json) passed. The final request after automatic
compaction included entry 1, revision 1, within a 384-byte budget.
The model returned the exact receipt and the user could see it. The final
prompt was 24,709 tokens. Three summary requests were observed. The note
was also supplied on intermediate excerpt turns, so this is a continuity
check. It cannot isolate the effect of retrieval from retained history.

[Paired replay](07-paired.json) passed with all 10 expected notes, 10/10
exact positive answers with memory and 0/10 paused. Both arms correctly
abstained on 3/3 missing values. No wrong-tier, replaced or foreign note
was supplied. The first enabled prompt used 27,651 tokens and took 45.77 s
to complete. Twelve subsequent questions with cached prefixes took
0.20–0.63 s each (median 0.47 s, 2–4 output tokens). The engine charged
at most 10.79 GiB for the replay and 10.85 GiB for the UI trial, both below
12 GiB. These are engine readings, not total host memory. The source build
used the existing signed native reader and verified IQ1 release shards.

Accept the bounded fallback for this workload. Exact matches on the same
small, synthetic cases do not establish accuracy on new tasks or physical
16 GiB performance. Future validation should use held-out natural-language
queries, larger private libraries, and a physical 16 GiB machine.
