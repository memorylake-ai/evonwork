# Select a baseline for local Playground answers

## Prior result

The [startup report round](20270102T052910Z-startup-reports.md) proposed
an isolated Responses request. This review keeps that test and defines
its observable result against an external contract before implementation.

## First principles

Supported — A user selecting Responses needs a usable answer. Tracing the
request shows the console and gateway accept it but the local service
rejects the route before it can reach the reader.

## Occam

Supported — Use the published basic and streaming cases as references for
local fixtures. Reuse the existing authentication, admission, usage and
cancellation path. A separate proxy would duplicate those controls. Revisit
the adapter if the reader cannot express a required output item.

## Pareto

Partial — Three rounds covered running, offline and startup checks. Another
report refinement cannot unblock the missing generation path. Frequency
of Responses use on 16 GiB Macs is unknown.

## Decision rule

Inspect both Playground generation paths. Prefer the missing path when
one ends in a deterministic rejection and a public reference defines a
checkable result. Stop if a newer implementation already serves it.

## Results

At 56615e3, 1 of 2 generation paths matches a local POST handler. Chat
matches and Responses reaches the unsupported-route branch. Source inspection
only. No runtime change, no new dependencies and no change to route coverage.

## Failures and limits

Unmeasured on hardware. No requests, retries, model runs or benchmark
samples. No external suite executed. The reference covers more than the
stateless local subset. A passing text case cannot qualify streams or tools.

## Decision

Keep — Prioritize the local adapter. Compare against the public cases
offline with synthetic input and the existing SDK expectations. Reject
the approach if it requires bypassing request controls or storing history.

## Next test

Use a temporary owner endpoint and mock reader. Require exactly one reader
request for a valid stateless text input, matching output text and usage,
and zero reader calls for stored or linked input. For streaming, check
that the first text delta reaches Playground before completion and the
assembled text matches the final item. A failed or interrupted stream must
never produce a successful receipt. If either path fails, isolate the first
divergent event before retrying. Verify tool round trips separately.

## Evidence

Source 56615e3bbe856d48152cc418d31983fa6c327f3c.
Compare the [console](../../desktop/core/src/console.rs),
[gateway](../../desktop/core/src/gateway.rs),
[local service](../../desktop/core/src/engine/service.rs),
[event consumer](../../src/evoninfer/static/playground-protocol.js)
and [SDK expectations](../../tests/test_api.py).
Reviewed the [Open Responses specification](https://www.openresponses.org/specification)
of 2026-04-24 and [acceptance cases](https://www.openresponses.org/compliance)
on 2027-01-02. They define interoperable events and final output.
They provide no evidence of local speed or memory use.
