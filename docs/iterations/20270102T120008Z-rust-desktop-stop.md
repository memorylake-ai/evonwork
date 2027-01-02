# Stop the current background server and preserve the next start

## Prior result

The [Quick Start check](20270102T114724Z-rust-quick-start.md)
showed an online background service with no Stop control. Its next
test targeted an idle service and an unchanged preference after
reopening. At 62fbaf8 the local status returned stop support false.
An explicit Stop with the correct runtime returned HTTP 409 and the
fake controller recorded zero unloads.

## First principles

Supported — A user on a 16 GiB Mac needs to release the current
reader while retaining the next startup choice. A response alone
cannot establish either result. Check the reader and listening port,
then open a new console, read the setting and start a second reader.
The test also tried to unload a busy reader and a changed runtime.

## Occam

Supported — Reuse the header action, private stop socket, ownership
checks and per-user service lock. Derive the hint from the selected
owner and matching local runtime without spawning a job inspection
on every status refresh. Recheck the job and require permission from
its process at Stop. Bind a socket without listening to check port
release. This avoids contacting a replacement listener. Disabling
and re-enabling the preference would require two extra state changes
with an interruption window.

## Pareto

Partial — A reproducible failure to stop an idle server blocks an
entire action. Fixing it has priority over refining an unmeasured
launch time. The control is still behind the development gate.
The proportion of users who want background mode and the amount of
memory recovered in practice are unknown.

## Decision rule

Require exactly one unload for the selected idle runtime, a closed
reader, a reusable port and an enabled choice after reopening.
Require a new runtime after starting again. Reject a queued request,
missing or stale runtime, changed job, non-owner and duplicate Stop
without another unload. Check HTTP, screenshots, job and store together.
Keep the distribution gate closed. Roll back the route on ambiguous
ownership, interrupted work, premature success or a lost preference.

## Results

One M2 Max with 96 GiB, temporary homes, a test-only Rust controller,
a simulated job command and a substitute reader. The same idle probe
reported support true, HTTP 200, one unload and a retained preference.
A duplicate returned 409. The new console found the job unloaded and
the preference on. The test bound the released port before joining
the task and checked that the child was gone.

The queued, missing ID, stale ID, changed descriptor and foreign
job cases returned 409. A non-owner got 403. These six attempts
produced zero unloads, with the original child still alive. Separate
probes saw zero connections to a replacement listener during the
80 ms observation window and no removal of an inactive job. An
independent check held the port for 90 ms and verified that the
confirmation stayed pending until the socket closed.

Each WebKit click used a fresh window at 1300 by 840 with one private
home. Registration and unload counts are cumulative within one run.

| Action | HTTP | Switch and stored setting | Registrations | Unloads |
| --- | --- | --- | --- | --- |
| Enable | 200 | On | 0 | 0 |
| Start | 200 | On | 1 | 0 |
| Stop while queued | 409 | On | 1 | 0 |
| Stop after drain | 200 | On | 1 | 1 |
| Start again | 200 | On | 2 | 1 |
| Disable while queued | 409 | On | 2 | 1 |
| Disable after drain | 200 | Off | 2 | 2 |

I compared all seven final captures with the job file, stored setting,
HTTP result, fresh status and control command counts. The header showed
Stop while online. The two refusals kept the server online with a wait
message. After Stop the screen showed the offline state, a stopped
notice, an enabled preference and Start engine. After Disable the
preference was off. There was one POST per click. Each Start matched
a fresh authenticated status read. The two runtime IDs differed and
both readers exited with their port reusable.

The shared UI suite passed 127 cases with zero skips or errors. The
Rust run passed 79 unit and 10 console cases. The two ignored cases
ran separately and passed, one Harness reconnect and one WebKit login
test. The development app passed 13 WebKit cases and two native tests.
The Work capture shows two fixture replies and a memory sidebar entry.
The two records show saved counts 0 and 1 with the same 40 tools.
The memory save notice remains visually unverified.

The host digest matched the Cargo, staging, original bundle and ad hoc
test copies. The isolated copy passed strict signature verification
and offline self-tests with the provisioned v0.1.41-lts resources,
an empty PATH and no Python runtime in the bundle. The five login
commands remained unavailable in this default build.

## Failures and limits

The failed baseline is retained. An initial edit halted at a
non-unique source match before compilation. The scoped edit applied
to the intended handler. The first successful trial used a temporary
listener for the check. The final probe only binds the socket and has
its own negative control. Focused and full runs overlap and the two
WebKit runs used different development revisions.

The simulated job cannot establish installed launchd behavior, real
worker shutdown, macOS menu behavior or crash recovery. No real login
agent, model, performance experiment, 16 GiB device, production
signature or installer was involved. Memory, swap, energy, disk cost
and user wait times are unmeasured.

## Decision

Keep — Retain the verified desktop Stop behind the controller gate.
Leave the distribution switch disabled pending the remaining lifecycle
and installed checks.

## Next test

Choose background mode before the first Model setup with no previous
ready record. Does Prepare and start honor that choice and publish a
verified runtime only after the stream and tool checks succeed? Hold
verification and then fail it. Require a saved profile, no false ready
record and no second reader. If the foreground path still runs, isolate
the reviewed pending selection from the committed ready selection
before permitting a login job to serve it.

## Evidence

Source `901228c18c9dac67e68486c5d02c4b3a49025327`

Development host SHA-256 `1a4d1266bab2516966cb3b45bd4da79e8328ad43120870f6e910e6477159f613`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-stop-before | `2ece230fbdad8388c788a18ce4c85968f8927da94b5e96999fa05ca1359f7f7c` | 0 pass, 1 fail, 0 ignored, 0 measured, 76 filtered |
| ew-stop-bundle | `678af35c11a90e8242f5ff9e99eb8c7deb56f245a949dce4e5d0d8a0bb9e3615` | No test totals |
| ew-stop-clippy | `15e08944612f55812bf91f257294043367ab6492b136540ca3a5f1587651d21b` | No test totals |
| ew-stop-first | `29e78a5baa4048b69da41f2459cbc4a8674761fdf97010e7b5f09ba08031e596` | 1 pass, 0 fail, 0 ignored, 0 measured, 76 filtered |
| ew-stop-full | `b1c1681687d8b78c3e954835d98a5435bca13b8baf3d85bb3d3aeca77f588fef` | 79 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-stop-guards | `4d229f9b93838aa5734fef370a196bc37cda9c8ebe3778450a2dfe147a48f305` | 2 pass, 0 fail, 0 ignored, 0 measured, 76 filtered |
| ew-stop-layout | `d0d9ab7939ca9f9b3ee4e0580754cd6e4300877ca98c38a54dc32ff889f3bef9` | No test totals |
| ew-stop-lint1 | `b372ad49a96f78e0962d12f157f1568db48a1889875569cb44d10de0093a7fb1` | No test totals |
| ew-stop-native | `e083cf88ffb094f97ffc930e678dae5ad6181f71c35f8016e057e809a58c3f0e` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-stop-plan | `897e6ffe4475d77762e4d55bb150e4dac010fcde5faea6f69be8c5d3a9646fc1` | No test totals |
| ew-stop-port | `abedc09488f8cc6c32deca60fd9f2a95716e03003f58bed8596292b77ac69980` | 1 pass, 0 fail, 0 ignored, 0 measured, 79 filtered |
| ew-stop-screens | `2e3dacc72332e6f64e6b5f4eed4ee502f264a850fb9483dc25000e71ef60e10b` | No test totals |
| ew-stop-target | `5d69b0867c36a34e5ce4d326f5f64abce20bc1080e14193e0a4b05959bf5f7dd` | 22 pass, 0 fail, 1 ignored, 0 measured, 56 filtered |
| ew-stop-tauri | `d06b5e4981fda89c31312adab7d252ad940d2a20e80c7d7041856f09237df9e8` | No test totals |
| ew-stop-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-stop-ui1 | `fb54c8ae8dc502a218cce96471780f8669ffc5b22dfea16e4881a7192d5f993d` | 1 pass, 0 fail, 0 ignored, 0 measured, 77 filtered |
| ew-stop-webkit | `ce065eb9f93e45bdd3890e567baee5e8b903dc459b39ef343f7899fa1bd9e32c` | 1 pass, 0 fail, 0 ignored, 0 measured, 79 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
