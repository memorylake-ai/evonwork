# Replace the local owner key from Settings

## Prior result

The [first profile check](20270102T064210Z-first-profile.md) left
Change owner key as an unverified Rust integration gap. On f7cac7b the
8bbf9ef development bundle reproduced it. A single WebKit click in
Settings Access sent one request, received HTTP 404 and left the
credential unchanged. The screenshot showed Unknown console endpoint.

## First principles

Supported — A successful change must revoke the old owner's access on
subsequent requests and retain the chosen key across a restart. A notice
alone cannot establish either. The test compares private file contents,
authorization on real loopback HTTP requests, a new process reading the
same home and the continued separation of application credentials.

## Occam

Supported — Use the existing authenticated form, lifecycle lock, private
credential file and owned API listener. Stage a synchronized owner-only
file beside the original, recheck the selected connection and file,
then replace it while holding the console and service credential locks.
There is no extra management API on the inference port. Forwarding a new
owner secret to whatever occupies a saved address would trust a different
process. An offline port reservation instead blocks the change in that
case. No model reload or worker credential change is required.

## Pareto

Partial — A visible control for retiring an owner credential had no
working handler. Restoring it protects existing local users and the
SDK connection flow. One confirmed broken action took priority over
speculative changes to other Settings controls. Frequency and adoption
impact on 16 GiB Macs are unknown.

## Decision rule

See ew-key-plan. Require a single successful change, a cleared input,
persistence across a new host, no replacement in SQLite settings or the
change receipt and rejection of the old owner by the managed listener.
Require application keys to retain their existing access until revoked.
Reject stale, invalid, unauthorized or externally managed changes. Undo
the change if file and listener disagree or a different service receives
the replacement during rotation.

## Results

M2 Max 96 GiB, Rust 0.12.0 development bundle, private homes and empty
PATH. One baseline and one final WebKit attempt at 1300 by 840. The
offline click now returned 200 on one POST with only a changed flag.
The file matched the submitted value, the form cleared and the success
notice appeared. Reopening Settings showed a blank field. All three
probes from the new process used the replacement at a disposable local
listener. The SQLite settings check found no copy of the replacement.
The three owner screenshots were inspected and hashed in ew-key-screens.

A separate managed API fixture used a sleeping child. Before the change
the old owner could read diagnostics and the proposed key received 401
on the model list. Afterwards the old owner received 401 on both routes.
The replacement passed both and saw the same runtime ID. The credential
file had mode 0600. One application key retained model listing access,
received 401 for diagnostics and lost listing access after revocation.
The fixture rejected an occupied unmanaged port, conflicting lifecycle
operation, mismatched endpoint, application key, unsafe file permissions
and stale connection. The console also rejected six invalid bodies,
an unauthenticated request and an environment-managed replacement.

Rust formatting and Clippy passed. The full run passed 31 unit tests
and eight ordinary console tests. The one packaged Harness test omitted
from that pass ran separately and passed. All nine development WebKit
cases passed without skips. The separate shared UI gate passed native
checks and 127 browser cases. The XML contains 127 tests with no errors,
failures or skips and the source stamp matches ab95f30.

## Failures and limits

The first focused build failed with a borrowed temporary in a test
closure. Explicit argument types fixed it and both focused tests passed.
The first full check failed Clippy on an unnecessary path borrow.
The corrected run completed without suppressions. Logs include those
failures and the original 404. The managed fixture and offline UI scenario
are independent. They do not establish live model behavior, cancellation
of already authenticated requests or seamless continuation of an open
Work session. Existing clients may need to reconnect. Real 16 GiB results,
performance, resource use and monetary costs are unmeasured. No production
credential, engine download or release artifact was used.

## Decision

Keep — The local form now replaces the file and the owner's live API
credential without delegating to a third party. Retain the connection
change check for Work. Keep distribution blocked pending the remaining
Rust migration, production packaging and signed two-machine acceptance.

## Next test

Check the EvonMaxInfer auto-update toggle in Engine settings. The Rust
status includes a preference but a matching write route has not been
confirmed. Click it in a temporary offline home, reopen and compare the
display with the stored boolean. Reject malformed values and keep the
active engine untouched. If the switch is reachable, restore the missing
contract and distinguish preference storage from actual release staging.
Test selection and opt-out against local fixtures before enabling any
network work. Do not claim a download from a saved preference.

## Evidence

Source `ab95f309ad76f0f9aa959415a97afb78dc8e21b2`

Development host SHA-256 `9cb993176cceef8fd7ebbe4403f5bda3ced803c0cef18ab1351c0d7997bc61bc`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-key-before | `a386620b0eb42ac04dc1b00157a6473909567a4c63a9da11f760907148dd229e` | 0/1 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-key-check | `11bd29852699f6325db1f026b684e41a009611387556f17d09667ef2c4df10d4` | No test totals |
| ew-key-dev | `bbb4f49f0570ac763616ebca4655f8d11afb1e111be53803a5e0037d3580004a` | No test totals |
| ew-key-full | `30f5c23d5259fa2217f15268133b6896105047c72b08b88a0d126a97e401b8a8` | No test totals |
| ew-key-full2 | `29bc0b042270941f492fe00f32fd147d4c43cabcd1cee1ab3115b551fb55933e` | 31 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 8 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 8 filtered |
| ew-key-guard | `1f346b086e6cf8046f961cf2bc800c7d559967f9e5c95068497dc4d32f4d9e0b` | No test totals |
| ew-key-guard2 | `7e77e7544b8045ece5aba2f933f73ce059fab2e6024a132fd751d5dabe92edb3` | 1 pass, 0 fail, 0 ignored, 0 measured, 30 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 8 filtered |
| ew-key-plan | `f73e96e870e84271b171665bc33b2ff227a7269eb8f2380b17920ef64b447a3a` | No test totals |
| ew-key-screens | `11f084dbcb69919bfc88efcddb24b850d3bde351de7f31fd574aa6e841c826bd` | No test totals |
| ew-key-ui | `d515ead971b07f0c83825cf2b1f9df9c93f8f2851efbc8dbbdaaacea1ef3063e` | No test totals |
| ew-key-ui-passed.json | `2c9909e5eccbf4f33247a560de224bd247f87bdeef45118c344b904a3c3da2f2` | No test totals |
| ew-key-ui-tests.xml | `e20462b407b1939828070b5bc1fa3885075dd9ddd5bcc3ebc5c332084e4acca9` | No test totals |
| ew-key-webkit | `de8c90b6f7ffaf0c16a23e6f9283031188a77d3c83db0ed2ecea2017bb6de0bf` | 9/9 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
