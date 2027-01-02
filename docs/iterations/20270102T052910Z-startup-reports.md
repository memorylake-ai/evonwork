# Retain the outcome of a reviewed engine start

## Prior result

The [offline preflight round](20270102T051425Z-offline-preflight.md)
made reports available before download. Its next test asked whether a
reviewed startup survives reopening and whether recovery can accidentally
claim another worker's checks. This round exercised both with a private
reader and a temporary database.

## First principles

Supported — After a switch fails, a user needs to know which engine
actually answered and whether the earlier profile recovered. The checks
already run during setup. Their result must belong to that worker. A
freshly restored worker now starts with a fresh receipt. A deliberately
stale tool response produced a failure record, while the restored service
had no verified report link or inherited probe measurements.

## Occam

Supported — Use the same probe, bounded ten-entry history, and SQLite
transaction as profile activation. Leaving the result in the job loses it
on restart. A second model probe would add work and could give a different
answer. Separate failure persistence runs after recovery so a missing
report cannot replace the original failure message. Revisit that separation
if crash recovery requires tracking an unfinished attempt.

## Pareto

Partial — First setup and switching shared a concrete reporting gap on
the route to a first answer. One publication path covers both, with no
second resident model or additional prompt. The frequency and support
cost of these incidents on physical 16 GiB Macs are unknown. An independent
missing Responses route in the local service is the next functional gap.

## Decision rule

At d28c262 the Rust host saved no startup reports, and restoration copied
the prior worker's result including any measurements. This is a source
baseline. Require one matching report per successful reviewed launch,
a durable failure on a stale tool receipt, no inherited verification on
recovery and no extra entries on cancellation. Reject a change that
partially publishes a profile on a database failure, discloses local
details or starts another model solely to create a report.

## Results

Apple M2 Max 96 GiB, Rust 0.12.0 development host, isolated loopback
reader with small mapped test files. The final process test linked one
reviewed start at 16,384 tokens and one completed switch at 32,768 tokens
to their respective reports. A wrong ticket and a stale receipt each
produced a failed switch report. The stale receipt was injected after the
successful switch. The replacement retained the 32,768-token configuration
but had a new runtime ID, zero verification links and no prior TTFT or
tool-request fields. Reopening storage returned the failure followed by
the earlier success. Cancelling during verification added no report.

A separate transaction test injected two SQLite failures, one at the
history write and one at the subsequent ready-state write. Both left
the original library and endpoint intact, with zero successful reports
and no ready record. A clean commit then persisted one matching report.
Private fixture fields were absent from the exported report.

The preceding development suite had 25 unit, 6 console, 1 packaged
Harness and 4 WebKit passes. The final suite had 26 unit, 6 console,
1 packaged Harness and 4 WebKit passes. The additional case checks
transaction rollback. The process case was expanded in place.
Separately, make ui-lint passed 127 shared UI checks with zero skips
and exercised the native toolbar, menu and update highlights. The Rust
WebKit cases covered offline preflight, profiles, interrupted transfer
and Work memory. The new startup assertions ran at the service layer.

## Failures and limits

The two intermediate unit runs each passed 26 cases. The first simulated
recovery after a quick start that already had no probe measurements.
That case alone could miss a copied measurement. The second moved the
stale receipt to a switch away from a worker with verified measurements.
The full run retained that stronger test. The injected failures are expected
test inputs. The ordinary console suite ignored the packaged Harness
case, which ran separately with six other tests filtered. No retries were
pooled. Real inference, physical 16 GiB behavior, memory pressure, latency,
storage overhead and signed installer behavior are unmeasured. No paid
inference was used. A failed attempt may lack a report if the host exits
before it is saved or storage is unavailable.

## Decision

Keep on the Rust development branch. Revert if any saved success survives
a failed activation, or if quick start or recovery reuses live evidence.
Release qualification remains pending.

## Next test

The local Rust service currently accepts chat completions while Playground
also offers Responses. Use a temporary owner endpoint and mock reader to
exercise a stateless Responses request through the Rust service. Require
a correct output item and usage, and reject stored or linked requests
before calling the reader. Keep streaming and tool parity explicit if they
need separate tests. If the facade forwards a request with unsupported
semantics, fail closed and correct translation before enabling that path.

## Evidence

Source `d4ea44a33c024e07366c8e27044d1d7ffd464aba`

Development host SHA-256 `492952cc6bacbecaae93b08ec5b4525419ad7cfba16b8b079abb77a7fc7be473`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-startreport-all | `796e0ae18c9c321d7fba2760f5e67c4ffd1730474da5fbd936cbea15707120ff` | 26 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 6 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 6 filtered |
| ew-startreport-clippy | `e39460cfa684ba081bccdefbb5ad24e4bb600fa118380140e91339109c4802f5` | No test totals |
| ew-startreport-clippy2 | `0425ca2b399612919cdcfc4343dbb119783b8a6c73817be6ac489b2738f4dc4b` | No test totals |
| ew-startreport-dev | `3aac0e45b1c6e0033fcd1a7238dfe2a0905943efcc343ecd76b160bb8c52a38c` | No test totals |
| ew-startreport-first | `949a98d55879558fa70992df9db9e9bede9cc430e4bc2c8b55a36c953655ebd7` | 26 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-startreport-initial | `2612743d66c8b8f638900677b10238c523f9ffb243839e4ba7df3814893a3c4b` | No test totals |
| ew-startreport-journal | `dd8b4f73c8e7bbc3b706a0435df212f45787d2b2fa8d27558ab20f0a501a7955` | 5/5 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-startreport-plan | `3dab95d665b04359453745084c1724cdaf6d4d6ca6c91a971c49ac5c5b90bf29` | No test totals |
| ew-startreport-second | `fe9386936753b4d5bd63c8c9925f6c00f83921870f783e02173982e6ac3a862f` | 26 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-startreport-ui | `e445e26be58ef2b9792065edf8406c5a4786874b899f7b11a1c1ebf5824ec18a` | No test totals |
| ew-startreport-ui-passed.json | `67a9d054c6505e04b8271f1d84df963ebcdd7ffe28a1830cc2af3d9f4d828eb8` | No test totals |
| ew-startreport-ui-tests.xml | `ac9d1121186708dc6ca84e3c960751153f41587eb0ec1b762dfdea1a43110015` | No test totals |
| ew-startreport-webkit | `6c5a13d7d50828fbabc01d2deec6c2e51d62b0b9807513a1ad2352464711dc5e` | 4/4 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
