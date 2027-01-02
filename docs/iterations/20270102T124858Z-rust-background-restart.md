# Restart an idle background server from Settings

## Prior result

[Lost desktop approval](20270102T122640Z-rust-startup-disconnect.md)
released a pending reader and verified two explicit retries. Its next
test used an idle, reviewed, already serving background job. On 28ca299,
the local status had no restart flag. The request with the right runtime
and revision returned HTTP 409 and zero unloads. The console required
a foreground server even though it already owned the background job.

## First principles

Supported — A change in Settings must reach the reader that answers
the next request. The old listener can close before the worker exits.
On a memory-constrained Mac, wait for the old runtime to confirm
cleanup and check port release before registering its replacement.
Bind the reply to the new runtime and compare the running context to
the saved setting. Hold the old worker lock to challenge the ordering.

## Occam

Supported — Use the existing Restart action, per-user service lock,
idle stop permission, approved selection and Quick Start checks.
One small review key distinguishes a saved preferences change from
a different profile. One completion marker identifies a drained
runtime. Two browser requests for Stop and Start would allow a
competing launch between them. A second persistent controller would
add another owner. Keep the existing login controller isolated until
installed testing.

## Pareto

Partial — A previously unavailable action reproduced in a single
request. The fix also covers applying a saved context on the same
port. Frequency in production and the benefit to a 16 GiB Mac are
unknown. Cross-profile replacement and port migration have different
ownership checks and stay outside this change.

## Decision rule

Require one unload and one different, verified live runtime for an
idle restart. Reject stale settings, a missing or stale runtime,
changed selection and waiting work before unloading. Require zero
replacement launches while cleanup is held. Use a WebKit click to
change context, then check the saved revision, running context, new
runtime, screenshot and control counts. Withdraw the action on a
false success, interrupted busy reader or unconfirmed cleanup.

## Results

One Apple M2 Max with 96 GiB. Rust development source 4e80bd2 used
temporary homes and a simulated login controller. The worker fixture
was a real sleep subprocess with synthetic readiness.

The unchanged-context case returned 200 with a new runtime and
32,768 tokens. It recorded one unload and one replacement. While
the old worker lock was held, its child was alive and no second
registration occurred in the 100 ms observation after the unload
command. The test checked the old child was gone before creating
the replacement and withheld its listener to check for early success.

A queued request, missing ID, stale ID, stale revision, mismatched
review, wrong shard size and changed API port each returned 409.
These seven cases had zero unloads. A duplicate using the former ID
returned 409 after success. A non-owner received 403. The preference
remained enabled.

The WebKit fixture opened fresh windows against one temporary home.
I inspected seven unique Settings captures for eight actions. Start
and relaunch had identical screenshot digests. Enable left the server
offline with the switch on. A queued Stop showed a wait notice and
returned 409. Idle Stop left the preference on. After relaunch the
running context was 32,768. Save and restart sent one restart request
with revision 8. The running label, input and success notice displayed
65,536. Diagnostics reported the same new runtime as the response,
and both the saved profile settings and replacement used that context.
A queued Disable returned 409 with a wait notice. After drain the
switch turned off and the status went offline. The controller recorded
three registrations and three removals, and all readers exited.

The serial regression passed 127 shared UI checks, 82 Rust unit tests,
10 console tests, two native tests, 13 WebKit tests, Clippy and Work
TTFT contract lint. Both tests ignored by the default Rust run passed
in their dedicated packaged Harness and background WebKit runs. The
ad hoc development app passed offline checks and strict signature
verification, with the same Rust host digest in four copies. All five
production login actions remained gated. The Work capture showed
two synthetic replies and a Memory sidebar entry. Both requests
carried the same 40 tools with saved counts of zero then one.
The capture showed no inline memory notice. Its consistency remains
unverified.

## Failures and limits

The first test draft did not compile because the held worker guard
needed mutable access. The corrected baseline reproduced the idle
refusal. The initial fixed probe and final expanded probe share
fixtures with the full run. The two WebKit runs are regression
checks on the same host. They do not provide independent samples of
real login or engine behavior. The held lock is a synchronization
test. No inference, startup benchmark, physical 16 GiB qualification,
real launchd replacement, production signing or installation.
User wait, memory, swap, energy and disk costs are unmeasured.
A replacement that fails after the old reader stops can leave
the server offline. Recovery from that case remains unverified.

## Decision

Keep — Retain the guarded action inside the isolated development
controller. Continue blocking distribution until restart recovery,
profile switching and installed checks pass. Reject a changed port
before stopping the old job.

## Next test

Make the replacement login exit cleanly after registration and before
readiness. Check that the desktop reports a failure, preserves the
review and allows one explicit retry with no duplicate reader. If
the console waits for the full start timeout or reports success,
bind failure detection to the observed job and runtime and repeat
with a delayed but healthy replacement as the control.

## Evidence

Source `4e80bd2531e52500ba547b0216e1471ea61d8762`

Development host SHA-256 `31d4d4c78025c077161e4270b558e17317abb62a52bc917a270eec779eb2f5fb`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-restart-before | `931d378777b516d82438637b235295105137e230f4f74079084573f059411475` | 0 pass, 1 fail, 0 ignored, 0 measured, 82 filtered |
| ew-restart-bundle | `fec6e97c221432f9dfcf2cda8fae054f52bbb52fd8e6e9469d545ea3ac50fcb7` | No test totals |
| ew-restart-clippy | `e4eefc3ac104d235f4e06122692e00665d53a3bcb3e8709c4df24385329127b6` | No test totals |
| ew-restart-clippy1 | `5d9877f01174668cef14d831280dad2610eda7c99aa1c8634b6853a879649ae3` | No test totals |
| ew-restart-ft1 | `0cde4ac739ee4abb2446209fd04d505197f0450abd00bf99112d9c8d39969ea5` | 1 pass, 0 fail, 0 ignored, 0 measured, 82 filtered |
| ew-restart-full | `20643b6a9937950351ff61866b980093a08ab6434c0e828d8633e661e32f3841` | 82 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-restart-layout | `2f7497ae431b8069573aa5b5b07e3ae177e8cae4c53d88011b7115a7be3dc05a` | No test totals |
| ew-restart-native | `53c7293cbed752f74165c2503fe28b2191927c519bede8160b1011e9b85a0f2d` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-restart-plan | `957dc9fbfccfee8a71520f1662a144848a16a174244aedd7eca482fcdb15c6cb` | No test totals |
| ew-restart-probe-compile | `3d98ef50163b50b1ffff4ed97b5e885f4b92f6a3c2e966e6cfa374a8e8ab6dcf` | No test totals |
| ew-restart-screens | `81dd1322d92550dc7cbc310589abaca2836de6edf51fa1b276ae255d8e3f1d75` | No test totals |
| ew-restart-target | `e444c2762156c4b612b1aa3229329afa786a02a8d494818a85858bc57072c49e` | 1 pass, 0 fail, 0 ignored, 0 measured, 82 filtered |
| ew-restart-tauri | `f84126786d7d2d3a8f4dc4f7bf582f9bf850134c34591894bc6bc8ac7816d4b3` | No test totals |
| ew-restart-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-restart-ui1 | `8eedf6eb477f7824f70a26a9caeef794cb9bf06279b2be48cf788deee0732f66` | 1 pass, 0 fail, 0 ignored, 0 measured, 82 filtered |
| ew-restart-webkit | `461c155f1737e60ef3877171418fbef89b3a8728e9eb235d7d2ff7e7a654f7a3` | 1 pass, 0 fail, 0 ignored, 0 measured, 82 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
