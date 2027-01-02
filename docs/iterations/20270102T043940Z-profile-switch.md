# Restore the running profile when replacement fails

## Prior result

The [first-start iteration](20270102T042717Z-first-start.md) could verify
a stopped server. Its next test passed with isolated readers. This entry
reconstructs the decisions from the implementation and archived checks.

## First principles

Supported — A switch needs consent for the exact running instance, service
continuity for accepted requests and a bounded resident model count. A
per-home exclusive lock in the process fixture detects overlapping readers.
The previous listener stays reserved through recovery.

## Occam

Supported — Retain the listener and launch settings. Reuse the checked IQ1
installation and existing request gate. Keeping a second model warm would
consume memory throughout the switch. Support one port and one default
library until safe recovery across ports has its own tests.

## Pareto

Partial — The old host rejected all live switches. Losing a working server
on a bad replacement costs another manual setup. Cover cancellation and
failure on the shared IQ1 path first. No installed-base data establishes
what fraction of users switch profiles.

## Decision rule

Reconstructed from the fixture. Stop only after accepted requests finish,
reject stale consent, keep one reader at a time and restore the original
profile after a rejected replacement. Never count recovery as a successful
switch. Reject the change if a bad candidate earns a verified receipt.

## Results

The baseline blocked switching. The process case exercised one successful
change from 16,384 to 32,768 tokens. Cancellation before shutdown kept
the original PID. Cancellation after shutdown and incorrect tool arguments
both restored the old profile with a fresh identity. These are scenarios
in one fixture, not independent reliability trials. Final checks passed
23/23 unit cases, up from 22, plus 5/5 console, 1/1 packaged Harness and
3/3 WebKit. The extra unit case checks request draining.

## Failures and limits

An initial development compile exposed a response borrow across an await.
Capturing only the failure status fixed it. No separate compiler log was
archived. Real weights, desktop switch confirmation, memory pressure and
time to restored service on a physical 16 GiB Mac remain unmeasured.
Recovery cannot safely start if previous process cleanup is uncertain.

## Decision

Keep in the Rust development branch. Do not promote the image. Revisit if
the old process cannot be reaped or active requests are lost.

## Next test

Verify an already running owned engine without restarting. A stale runtime
must fail without touching the current worker. Keep the original PID and
persist only the matching verification report.

## Evidence

Source `11751e5e6e69da7533f405633a216dfb64c58a57`

Development host SHA-256 `4fa3a95c12a69d0f6c98ebd424b0af95a91e8b7b1b5949ca7bd3faa121150fdb`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-switch-all | `dd073c4730842208f75100b3d602ae210d15879071e65f7087a1aeee642d0ab2` | 23 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 5 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 5 filtered |
| ew-switch-dev | `05aec067916d5911c55b6ccebcc60e403092b28a0a3f1ce690c00120050f0227` | No test totals |
| ew-switch-first | `0083b444f989f5237073efe2696e2539c7daa4fc8ae83c575f4c55d6001b6550` | 23 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-switch-lint | `efaff7ff88d6a4b68074e377d7affdfa6f3397c197c90cb34a002affcba71e46` | No test totals |
| ew-switch-second | `08e25ee4dad13511e16dc7a450d65d6431a4dcff0a20f323c62abb3fadb5aafb` | 23 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-switch-webkit | `c389227f08cfb3bfce30ea8092c01850310e766f396a23799f8ca3b7edad1aa2` | 3/3 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
