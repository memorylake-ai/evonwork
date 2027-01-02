# Confirm a prepared profile switch while the local server runs in the background

## Prior result

[Background retry](20270102T130340Z-rust-background-retry.md)
covered restarting one profile. Its next test found that the desktop
could not recognize a running background reader when reviewing a switch.
On 268eb80 the review reported no listener and the start route
returned HTTP 409 even with the exact active runtime and consent.

## First principles

Supported — Switching must preserve the running service until the
replacement files and authority to stop are checked. On a 16 GiB Mac
two readers could compete for memory. A stored runtime and socket can
help prepare a confirmation. Only an authenticated live process with
idle admission can authorize removal. A replacement must prove that
its stream and tool response match the request before replacing the
saved ready record.

## Occam

Supported — Reuse the approved setup trial, the same package as the
login controller and the restart path for idle shutdown, release of
the port and confirmation of worker cleanup. A separate Stop from the
desktop would lose the binding between consent and the reader. A new
supervisor would duplicate process ownership. Revisit only if the
existing service lock cannot protect recovery.

## Pareto

Partial — A reproducible refusal prevents switching from a running
background profile. One reviewed path covers prepared profiles sharing
the installed IQ1 package and port without changing the Work session.
The frequency in deployed builds and the share of users with a pinned
default are unknown. Changing defaults and ports remains separate.

## Decision rule

Require zero unloads for missing or stale consent, changed revision,
a busy reader, a pinned default and damaged files. Require one unload
before a single replacement starts, with no premature change to the
ready profile. Match live identity and context to a successful trial.
Reject a trial that returns the wrong ticket even if the text stream
is correct. Retain the old ready record and release the port and
reader lock. Hold the UI gate until failed switches can restore service.

## Results

One M2 Max with 96 GiB ran development source a8118ac against a
temporary home, simulated job controller, two 16 KiB fixture shards
and child processes with scripted responses. The prior source received
the same initial test. The fixture supplied a valid review token using
the tiny package in both versions. The original review route used the
production package sizes and could not identify the background reader.
The original submission rejected the runtime before file checks.

| Check | Baseline | Updated |
| --- | --- | --- |
| Review of B with A active | Listener absent | Exact runtime and confirmation, zero download |
| Active ticket on A | HTTP 409 before validation | HTTP 200 job submission, terminal busy failure, no unload |
| Idle A with confirmation | HTTP 409 | HTTP 200 job submission, one unload, one B launch |
| Replayed approval after switch | Unreached | HTTP 409 |

The first positive case passed. An expanded test then exercised two
independent temporary homes, one with the expected ticket and one with
a mismatched ticket. In each, six invalid payloads returned 409. Busy,
pinned and same-length corrupted shard cases failed without unloading
A. Before starting the candidate, A had exited, the last ready record
was unchanged and B had no verification mark.

With the expected ticket the stored profile was B, the new runtime
matched the live endpoint, diagnostics returned context 16384 and the
stored fingerprint matched the reviewed token. The stream yielded 42
and the tool round trip took two requests. Returning Q-218 in place
of Q-104 produced a failed report. Both readers had been removed, the
pending trial was cleared, B was unverified and A's previous record
remained. The test reacquired the reader lock and bound the same port.

Serial regression passed 85 Rust unit tests, 10 console tests,
two native tests, 13 WebKit cases and 127 shared UI checks. Both
tests ignored by default passed separately with the packaged Harness
and the WebKit controller. Clippy and the Work TTFT contract lint
passed. All four Rust host digests agreed, the development bundle
passed ad hoc signature and offline checks, and all five real service
commands remained disabled.

For the separate Settings restart regression, the two inspected WebKit
captures showed the offline EVON-SRV-019 panel with a visible Start
engine action and then an online server with 65,536 tokens. The trace
showed no automatic start and matched revision 8 and the recovered
runtime after a single click. These captures cover retrying the same
profile only.

## Failures and limits

The baseline failed once as expected. After a bad trial the saved
record survives but the old reader is offline. No automatic retry or
restoration was attempted. The trial registration also writes selection
and review metadata, so the ready record alone cannot establish a safe
restart. The fixture cannot qualify launchd or real model behavior.
Unmeasured — latency, memory, energy and storage traffic with full
weights, including the cost of a preflight hash. No 16 GiB test,
production signing, installer, real login service or inference.
The API and regression runs share fixtures and are not independent
performance samples. The switch itself has no UI acceptance result.

## Decision

Keep — Retain the reviewed switch in the isolated controller. Hold
distribution and background switch enablement. Revert this path on
any stale approval causing an unload, overlapping readers, or an
unverified candidate being marked ready.

## Next test

Inject a wrong tool ticket after A has stopped. Check the saved
selection, review metadata and ownership before trying to restore A.
Require confirmed cleanup of B and unchanged settings and permission.
Verify one restored A with a fresh runtime and a failed B report.
If cleanup is ambiguous or a setting changes, require zero automatic
starts and preserve the manual recovery path. Keep the UI gate closed
until both outcomes are verified.

## Evidence
Source `a8118ac266ec1a0cec33c5c36abe785a35216128`

Development host SHA-256 `de710e1da09d6158303cc7e979e0ee6e1891d6b6f310639271bc28dcc566f8ba`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-switch-before | `a28d29fcca32dca017bdeeb5d665211f76da206d41960310c43b98fa79f67eb7` | 0 pass, 1 fail, 0 ignored, 0 measured, 85 filtered |
| ew-switch-bundle | `0f2ccc44b481ecd9395d33582c92008d74a2d1d3da2098e4cfea9ce48e8a5380` | No test totals |
| ew-switch-clippy | `a41051563a4cb5fc1b1bcdd9aa0ba28ca80f7736d629d90cc138218756e8e3a9` | No test totals |
| ew-switch-expanded | `87298a6eb427c305c1fca77410568ab216ed5f13e2bc878876b71b83d9da1935` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered |
| ew-switch-full | `7cf3b6d49d17f0acf6853349b2d0be8bb40e96c11ec3e6c98599aaa9dd65edf2` | 85 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-switch-layout | `755e8fa22a6b5e15080f0f8ebbe2396ab13c61fa5356f20e7ff501f22e0e798f` | No test totals |
| ew-switch-native | `746e0fdd993a212d5b4bddd3a2b7e393f61bc19b90eec319c5109adf3ac1cdc5` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-switch-plan | `783a2b9d3bc057f3c9d461bd7c25ea46ebe9c386ad92425543c892028e61ae72` | No test totals |
| ew-switch-screens | `315c1bad3cb514ecf88cb67b20de1c55aabe5a06f734533c36c4223b71f62c96` | No test totals |
| ew-switch-target | `053ac712488708acf97c8ee069a499790a901d1b905a7d4d50b991718a10db44` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered |
| ew-switch-tauri | `2fc968e2c9f865c9b8b0ac22e030bb58e9ec6725320e70bf4c35c11aec15b8f8` | No test totals |
| ew-switch-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-switch-webkit | `bb6ffb3e414e45139fa5b65f80d052c6d9823e9d1735d8a3a9a6b7c37a72c2fe` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
