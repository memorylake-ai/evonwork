# Return a Playground tool result without accepting a different ticket

## Prior result

The [text adapter](20270102T055442Z-playground-text.md) left a selectable
Agent tool path unverified. The first authenticated request for a function
failed with HTTP 400 on 017eeee. This iteration followed the proposed
read_ci_run test and checked both directions against a temporary reader.
It reused the [Open Responses reference](20270102T053519Z-external-baselines.md)
for function items, call IDs and event order. No public tester was used.

## First principles

Supported — A user needs the requested ticket, a result for that call and
a chance to correct a mismatch. The first passing browser check still showed
Complete beside Q-105 when the user asked for Q-104. The screenshot exposed
that difference. A later counterexample appended -old to the right receipt.
Matching a substring accepted it. Both now display Failed and retain a retry.

## Occam

Supported — Share the existing admission, authentication, reader and usage
meter. Delay a single proposed action until the reader terminates correctly.
Keep manual return in the browser. A second executor would add permission
and process costs without improving this example. Strict schemas and parallel
calls require separate guarantees. Leave those requests explicitly unsupported.

## Pareto

Partial — The first request consistently failed on the tested path, preventing
even one result. Repairing it takes precedence over adding new device features.
This change leaves the Work prompt, plugin list and bundled engine alone.
Frequency, memory impact and benefit to users on 16 GiB hardware are unknown.

## Decision rule

At 017eeee require one unambiguous proposal for Q-104 in each of direct and
fragmented modes, exact ID and receipt replay and zero extra reader requests
for mismatched or repeated IDs. Withhold malformed or incomplete actions.
Require the visible result to agree with the local fixture. Preserve a retry
on failure and reject a successful UI label contradicted by the result.
Roll back if an invalid action escapes or the ordinary text stream regresses.

## Results

Apple M2 Max, 96 GiB, local 0.12.0 Rust development build. One initial
400 failure became two HTTP 200 proposals and two matching streamed replies.
For each pair the test generated a fresh receipt, inspected the private
reader input and compared the returned text. Four invalid replays received
400 and the reader saw exactly four accepted requests. Seven invalid output
variants emitted no action. A valid stream withheld the proposal until
the end marker even with byte-at-a-time delivery.

The separate WebKit simulation sent eight requests in two conversations.
It checked the manual return against the exact function name, ID, arguments,
status and receipt. The wrong ticket, stale receipt, matching prefix with
a suffix and reversed JSON status each failed. Three manual retries reused
identical input. The last displayed a matching plain text answer. The
inspector and conversation labels agree in the reviewed failure and retry
images. The screen manifest covers 23 local images including earlier attempts.

The final rust-work-test run passed 30 unit and six ordinary console cases.
The one excluded Harness case passed separately with the other six filtered.
The rebuilt development bundle passed its empty PATH self-test. All six
development WebKit cases passed with zero skips.
The separate make ui-lint regression on e2168f2 ran the native checks
and 127 browser checks in the existing test environment. The archived
XML reports zero failures, errors and skips. The UI stamp matches the
source commit. This regression exercises shared surfaces with test
fixtures and does not establish Rust API parity or release readiness.

## Failures and limits

A focused Node invocation incorrectly treated the app path as a test.
The corrected invocation against the unchanged development app reproduced
the prefix error. The second full Rust and WebKit runs used the corrected
client. The check grades one built-in example. Plain text matching cannot
verify arbitrary semantics or translations. Each function takes object
arguments up to 65536 bytes. Full schema validation, strict functions,
parallel calls and structured answers are outside this change.

The WebKit test uses an independent mock HTTP server. The Rust adapter test
uses an isolated private reader. Neither verifies the real model. No live
inference, external action, benchmark, production signing or release ran.
Memory, energy, 16 GiB performance, monetary cost and user impact remain
unmeasured. Only development fixtures and existing local assets were used.
The production build still packages scripts/client_host.py via PyInstaller.
Its core cannot be released under the current migration requirement.

## Decision

Keep — Retain the stateless adapter and example checks on the Rust branch.
Do not distribute this development host. Reject any candidate that forwards
a partial action, changes the returned call ID or marks a known mismatch
as a success. Defer cross-device functionality as requested.

## Next test

Can a user return from a different endpoint to Set up this Mac while the
local engine is offline? Seven endpoint strings in the existing UI lack
literal matches in the Rust source. This is a search result, not seven
confirmed failures. Start with setup/local because it controls access to
first local setup. Use two isolated loopback addresses, click the existing
button and verify the persisted target on reopen, no remote credential
reuse, no automatic start and no request to an untrusted destination.
If broken, repair this path using existing connection state and reject
nonlocal saved addresses. If already working, move to the next proven
migration gap. Keep structured output and production packaging on the list.

## Evidence

Source `e2168f22b6ea4c90e59864d07672c872ad8e44d3`

Development host SHA-256 `6d094e3354ea6af20293ee2af1d81dca75cdc58706c2a4bde441db77613121f1`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-calls-all | `b590158239897ad6e77bb0fe60737ddba53d4983294a094a69faaf4c0607d2e6` | 30 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 6 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 6 filtered |
| ew-calls-all2 | `a266cb4057b2d109382244ca3e4f54673b71e86aa88b1c1a3f9b1407a92fa7c4` | 30 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 6 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 6 filtered |
| ew-calls-baseline | `2d9efa424af43363805fe159544e56eac19912496a8f6a6586bb949aee12f36a` | 0 pass, 1 fail, 0 ignored, 0 measured, 28 filtered |
| ew-calls-browser-first | `4d2c8f3383f3fefff484aefd287c4f82972aed6f48624ea0fd25d2b9851c8bda` | 1/1 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-calls-clippy | `ad134035e54b5140476db6f66ac8178a2d90c8e2d1515a78f3d79f841ad701b8` | No test totals |
| ew-calls-dev | `25c3019300305c4cac8f80a83d61878b1ca45f42813054d7b3117d22b0039e5a` | No test totals |
| ew-calls-dev2 | `b73659de29f064aba6ca5421ce5f5a195bcb477e4b611e32f6a6d63c53ff0095` | No test totals |
| ew-calls-first | `bfe30d118b8ecb8e1f58e0335d4889b0ee6d9e6437f781f734314940b737b7e5` | 1 pass, 0 fail, 0 ignored, 0 measured, 28 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-calls-followup | `36f05681a33576472eb3944faf8c8470e14d6fca621305e03cfbf75a758898ee` | No test totals |
| ew-calls-initial-host | `cc82eec5d30e06b98e3177c648bd05bc5e54cca23d06ef27f0ddad2a549d9fde` | No test totals |
| ew-calls-negative | `58b94b0f2354edb555d417c36b2e47c689150356b9c62056e2c2e27edb40479c` | 2 pass, 0 fail, 0 ignored, 0 measured, 28 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-calls-plan | `c8663e676d65f4b01d86dbb58bc373ccf26f5f5ad85fee0cf61befc9235b0ad6` | No test totals |
| ew-calls-prefix | `ab17cd6729225df0d537e6fea952d7e583a62bbdb0470f59367d93fb2eb0a506` | 0/2 pass, 2 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-calls-prefix2 | `2df42e069a75090de9e00e066ca5de95a6dfc5de9256b441a694990f1436dc9a` | 0/1 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-calls-screens | `ba42639e2de708095d011e48d5089eab4da586c973afc3e34b885dad2658aee1` | No test totals |
| ew-calls-ui | `4eb2b3f72d1a7962526e868d63a80eebf4c7c6555e5f0fe2a2263d37b1e964b7` | No test totals |
| ew-calls-ui-passed.json | `d53a109eb87a4b82b0c34d4798360e797f957ee9a9b65f5b7b1cf2fceb4a651f` | No test totals |
| ew-calls-ui-tests.xml | `b62e3c26bf8cb750e30c98cc0f63fed55e253883e77f01c3e87b21437d67a1b9` | No test totals |
| ew-calls-webkit | `727c867b59f33156bff39ec785b52c1b68a095097a11133945abcbf2be00016d` | 6/6 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-calls-webkit2 | `a002a4208ff16177f32ab183f6c6e41af729a01221ad3d504238e8c6100666ec` | 6/6 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
