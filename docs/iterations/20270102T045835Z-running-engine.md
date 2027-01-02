# Check a running local engine without restarting it

## Prior result

The [journal round](20270102T044700Z-iteration-records.md) retained the
profile switch follow-up. This round exercised it against the local process
fixture. An approval collected before a profile switch was rejected and
verification left the replacement process running.

## First principles

Supported — A user troubleshooting an office task needs evidence about
the engine serving that task. Starting another copy would test different
state and could compete for memory on a 16 GiB Mac. The test checked the
process ID, runtime ID, unchanged quick-start state and a fresh tool receipt.
Diagnostics remained reachable with a stalled response.

## Occam

Supported — Reuse the existing review, queue, startup probes, local storage
and report UI. Leaving review blocked prevents verification. A separate
diagnostic worker would add another lifecycle and could hide a fault in
the first worker. Consider a separate queue policy only if real checks
are shown to delay user work.

## Pareto

Partial — The missing operation blocks both Self-check and Model setup.
A single Rust path repairs both API entry points. The same fixture covers
cancellation, wrong-instance consent and a stale receipt. Offline preflight
is independent and still missing. No field data ranks these problems by
incidence, and the desktop interaction has yet to be qualified.

## Decision rule

At 809ac6f a verify review returned a block, start required a serve profile
and the overview always returned zero reports. This is a code baseline.
Require one successful live verification with zero process replacements,
zero profile mutations, rejection of a stale review before sending a prompt,
and failure on a stale receipt. A cancelled run must release admission and
produce no report. Retain only ten redacted outcomes after reopening.
Revert the route on a stale success, credential leak or unexpected restart.

## Results

On Apple M2 Max 96 GiB, Rust 0.12.0 development build with a simulated
reader and temporary state, the final process case observed one rejected
stale review, one cancelled stalled check with a duplicate start rejected,
one queued success and one stale-receipt failure. The PID and runtime ID
stayed unchanged. The success linked to diagnostics and the failure
cleared the link. Both completed outcomes remained in newest-first order.
A separate storage test retained the newest 10 of 11 inputs on reopen
and excluded the test credential, path and response content.

The previous fixture suite had 23 unit, 5 console, 1 packaged Harness
and 3 WebKit passes. The final run had 24 unit, 5 console, 1 packaged
Harness and 3 WebKit passes. The additional unit case tests storage.
The process case was expanded in place. WebKit covered profile operations,
interrupted download recovery and Work memory, without clicking Live check.

## Failures and limits

An initial compile failed on a missing import after a shell edit failed.
After adding the import the first unit run passed 23 and failed 1. The
temporary path included a symlink and SQLite refused it. Resolving the
fixture directory as the host does preserved the no-follow requirement.
The repeat passed all 24. The full run separately exercised the one
initially ignored Harness test with five previously run tests filtered.
Each completed live probe uses one decoder ticket and up to three local
requests. No paid model calls or release operations. Real 16 GiB memory
use, inference latency, wall time saved and adoption are unmeasured
during migration. Storage failure and UI error recovery need more coverage.

## Decision

Keep on the development branch. The fixture supports checking the
current worker without replacing it. Keep release qualification pending.

## Next test

Open Self-check offline in WebKit using an isolated home and click Run
preflight. Require a persisted configuration report on reopen with zero
downloads, zero model requests and no live verification badge. If any
side effect occurs, isolate preflight from the engine start path before
enabling it.

## Evidence

Source `7613df80d599f5b003204711a0c0e2384827fbd6`

Development host SHA-256 `8e90e601b1675828688d0588f16ee82f9173e6b6b6b58d9cc80d268286e08ca6`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-livecheck-all | `0b5dcce3843ad04cd707ccb001e77a90f8d949a64951d18d11d4ec0c125be9c7` | 24 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 5 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 5 filtered |
| ew-livecheck-clippy | `74d3e89a88353dc688a105f62ebe571c98d66730b9e9c3d0fe989ea396ca0630` | No test totals |
| ew-livecheck-clippy2 | `6889ba76560afa5900360e7dbe89577414bf22442fbe98478978b81635e80efa` | No test totals |
| ew-livecheck-dev | `ae71fc8063965e980496b1b70fca60f4577b28ce03939c4cd4381ed388b52b6f` | No test totals |
| ew-livecheck-first | `bfc5ea36000a2f406f07911b8806c56e65e34402d99ba5fe23228106096a2da7` | 23 pass, 1 fail, 0 ignored, 0 measured, 0 filtered |
| ew-livecheck-initial | `d83d0eeadef72cc346306b8c4a73e24c55c7d009dc4b08b2c71ef0160d13d1c9` | No test totals |
| ew-livecheck-lint | `cba7a3178c58f5b5635d9a83d5ee7b5f48886c6e0570d2b6b59c89daae083cc0` | No test totals |
| ew-livecheck-plan | `ee89ace6688af37583e79a92b5980a654a50956973aa3c49fe26d58f76027ab4` | No test totals |
| ew-livecheck-second | `c9950eee16dda2dc0e2dabfe961d0edfd07019ca0270c63c14f8ca5fa28c793b` | 24 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-livecheck-webkit | `61b7bbb907049251f75d5682c7dee2a6a7d0d4bc2095f5fefb329de7b65a27bd` | 3/3 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
