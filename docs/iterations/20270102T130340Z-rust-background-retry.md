# Retry a failed background restart from the error panel

## Prior result

[Idle background restart](20270102T124858Z-rust-background-restart.md)
verified a replacement reader. Its next test made the replacement
exit cleanly before readiness. On 79b7f49 an explicit retry already
worked in both cases. Neither request timed out or claimed success.
The actual defect was the guidance. One response blamed changed
settings and the other suggested investigating service ownership.

## First principles

Supported — To resume a task the user needs to know that the server
is offline, that settings survived and which action is safe. Confirm
the exit using the owned job under the service lock. A lost socket
with a reported live PID still blocks a second reader. Confirm the
actual effect of retry against the new runtime and saved revision.

## Occam

Supported — Keep one Start path and its ownership and review checks.
Use the existing startup diagnostic and clean exit status. An extra
status query is confined to failure handling. A new monitor would
duplicate that check. Automatic restart could repeatedly load an
invalid profile and leave a 16 GiB Mac under memory pressure.

## Pareto

Partial — A stopped server blocks every local task. Two reproducible
failures gave misleading instructions. One action on the existing
error panel addresses both without changing other diagnostics or
the normal start path. Production frequency and time saved remain
unknown. This test cannot explain every historical restart incident.

## Decision rule

Compare a clean exit before the control socket appears with an exit
during file verification. Require failure before the eight second
test timeout, an explicit saved-settings retry, unchanged review,
zero automatic retries and exactly one new runtime per user retry.
Refuse retry when just the socket vanishes and a PID is still present.
Keep busy and cancellation behavior. Reject false success, concurrent
readers, exposed private errors, or a visible stale error after retry.

## Results

Development source 3bbb77b on one Apple M2 Max with 96 GiB used
temporary homes, a simulated service controller and sleeping child
processes in place of model readers. Each API case used one failed
restart and one deliberate retry per version.

| Exit phase | Baseline HTTP and incident | Updated HTTP and incident | Explicit retry before and after |
| --- | --- | --- | --- |
| Before socket | 409 EVON-SRV-025 | 502 EVON-SRV-019 | 200 and 200 |
| During verification | 409 EVON-SRV-017 | 502 EVON-SRV-019 | 200 and 200 |

Both updated cases retained the review and preference. The old child
had exited before failure injection. The idle port was available and
the service needed attention. Each retry registered one replacement
and its ID matched the local service. A clean exit at registration
also returned 502. A missing socket with a reported PID returned 409
twice, with one registration and zero unloads. No raw verification
error appeared in the response.

I reviewed the first and final WebKit captures at 1300 by 840.
The final error panel shows Server offline, EVON-SRV-019 and a
visible Start engine button. The center hit test reached that button
without scrolling. The retained context input was 65536. There was
no duplicate toast. The same window issued one Start request after
the click and no earlier Start. Its response and diagnostics named
the same new runtime. The alert cleared and Settings showed Server
online and a running context of 65,536. The fixture checked revision
8 and an unchanged review in storage. Across the entire sequence
the controller recorded five registrations and five removals.
All readers closed and the port could be rebound.

The final serial checks passed 127 shared UI cases, 84 Rust unit
tests, 10 console tests, two native tests, 13 WebKit cases, Clippy
and Work TTFT contract lint. Both default ignored tests ran separately
and passed with the packaged Harness and WebKit controller. The
offline development bundle passed strict ad hoc signature checks.
The host digest matched all four copies. All five real login actions
remained gated.

## Failures and limits

The first WebKit sequence passed its assertions but failed visual
review. The toast covered the background label and the suggested
button was below the viewport. I added a visible hit test and a check
for the redundant toast. All runs share fixtures and a host. The
registration script supplies the status transition. An unavailable
or uncertain service status still cannot support a confirmed exit.
No inference, installed login job, production signing, installer test
or 16 GiB device run. End user wait, RAM, swap, disk and energy effects
are unmeasured. No improvement in retry success rate is claimed.

## Decision

Keep — Retain the manual action for confirmed early exits in the
isolated controller. Keep distribution disabled. Withdraw the retry
hint if an active reader is misidentified, an old profile is used
without approval, or an unconfirmed exit triggers a second launch.

## Next test

Use two prepared profiles in a disposable home. Keep A running in
the background and request B through the reviewed setup route.
Check whether the confirmed runtime is recognized when the desktop
has no foreground reader. Missing or stale confirmation and a busy
A must cause zero unloads. For a confirmed idle switch, require A
to close before a single B starts and B to pass the stream and tool
checks before committing it. If ownership is lost at approval,
establish that binding before enabling any stop.

## Evidence
Source `3bbb77bf3ee470818b5c5d4de1fb32993d465643`

Development host SHA-256 `f047add5b24bde6e7982514018c0f374cf2ebe619915334d7decb45cb90ad091`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-retry-before | `05a037e8482936118b12b3fb1c5bc4ee77c109573554aba6e0d191689a85107f` | 1 pass, 0 fail, 0 ignored, 0 measured, 83 filtered |
| ew-retry-bundle | `427113e041b4d986ce99854991b4b3b882e6dfd12e4b8136034d787891b0703d` | No test totals |
| ew-retry-clippy | `a41051563a4cb5fc1b1bcdd9aa0ba28ca80f7736d629d90cc138218756e8e3a9` | No test totals |
| ew-retry-clippy1 | `640d9e393154726267bf86d20cfdf66777c6eff91176d9fc63bfea466da7fd79` | No test totals |
| ew-retry-full | `3754054ff31bc677d436e0eb48529649c251623873cea33e6220f5e0db0f9830` | 84 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-retry-layout | `84e22b3c45cce705d040eb259aa4bf7ac059d7c9643e948cfc1278c6fb44585c` | No test totals |
| ew-retry-native | `720827fe9a691a703ffbef237eaccc6670fbc661b516b37126ef3ab3273d708f` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-retry-plan | `875f86282da25a9d3f53c89ba8fb262a8395d10ead78c4a08c02862fe0d8f6e0` | No test totals |
| ew-retry-screens | `37f3bb29448b9d1043fd53a9a9e96d07e1fc0750e04763bd4579e8074a210b9f` | No test totals |
| ew-retry-target | `fca55b3ac9e6a1db662ffc42d6df2dfc717fe4e83acf9545a62b6b4e6fcc444e` | 28 pass, 0 fail, 1 ignored, 0 measured, 56 filtered |
| ew-retry-tauri | `131cf9994fbe8d741a4b910de8acd32957f938e7f18bee85543ef6b6c021cd83` | No test totals |
| ew-retry-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-retry-ui1 | `79b0e5ff2fa89e90ad50ae661c4fbde516efb386e7813faf01cce173af6e1780` | 1 pass, 0 fail, 0 ignored, 0 measured, 84 filtered |
| ew-retry-ui2 | `af0d3fbfb35f14ef337de5d43b9f2c40712531d4eb71d6c3f5481f93beef6aaf` | 1 pass, 0 fail, 0 ignored, 0 measured, 84 filtered |
| ew-retry-webkit | `56e643ab297eba353785552272de9d2a4c8bf185cd1a11874ff852305497dd3a` | 1 pass, 0 fail, 0 ignored, 0 measured, 84 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
