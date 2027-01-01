# Work entry diagnostic, 1 January 2027 UTC

This is an offline client diagnostic on M2 Max, not an inference measurement or
installer qualification. Keep Build 32 (aeb035b) rejected. Use its distribution
host, matching staged web runtime, a disposable blank home with updates off,
headless WebKit at 1440 × 950 and a loopback fixture for the model list,
diagnostics (32K, 4096) and empty traces. Never send a completion. Measure
monotonic times from navigation through start, configuration write, authenticated
gateway readiness, frame response and visible editable composer. Keep errors,
time to host launch, new and repeated home measurements separate. Do not store
login URLs, credentials, user messages or full paths.

Compare the current 550 ms UI polling with bounded readiness notification on
the source host using the same runtime, fixture and renderer. Run a fresh
profile and two reopens per variant. Require a smaller median delay from
gateway readiness to the first frame, no new failures or stale mounts and
no regression above 20% in median navigation to editable composer. Check
authorization, timeout, disconnection and relaunch paths separately. If
profiling identifies a different dominant delay, record it separately.

## Packaging comparison

The first fixture launch failed the private-state mode check before navigation.
Retain that failure. With a 0700 home, the distribution client waited 4.163,
2.793 and 2.818 s between start response and model discovery, versus 0.084,
0.075 and 0.075 s on source. A local one-file import trace attributed 4.18 s
to aiohttp, including eight native extension imports of 0.48–0.54 s each.

Compare locally frozen one-file and directory builds with the same Python
environment, ad hoc identity, trace hook, HTML, runtime, machine, stub, fresh
home and two reopens. Accept a packaging candidate for further review only
if median pre-discovery delay drops by at least half without adding over
0.5 s to host launch or breaking the editor. Keep native parsers, authenticated
transport, code signing and hardened runtime checks intact. Do not attribute
source or ad hoc results to the signed image. Recheck in a new signed package.

### Diagnostic results

On M2 Max with the loopback fixture, the local one-file import trace showed
2.822, 2.839 and 2.598 s between the start response and model discovery.
The directory build showed 2.748, 0.067 and 0.070 s. Host launch took
0.716, 0.650 and 0.580 s versus 1.112, 0.083 and 0.080 s. The first
directory comparison accidentally ran the one-file executable again. Its
three observations and one parent-only stack sample are excluded from the
directory cohort. Check the executable size and adjacent runtime tree before
sampling. The first launch remains expensive. Keep the stable runtime paths
for repeated opens and verify that all eight extensions actually load from
the sealed application on the installer's offline self-test.

On source, the delay between the authenticated gateway file appearing and
the first frame response was 0.254, 0.496 and 0.508 s with the 550 ms timer.
With a bounded status wait it was 0.043, 0.026 and 0.056 s. Navigation to
the editable composer was 3.882, 3.880 and 3.894 s versus 3.565, 3.222 and
3.285 s. The generic status endpoint remains immediate. No change to session
content, plugin availability, tools, model requests or the engine preset.
These small, ordered diagnostics make no claim about production response
times or the first token on either Mac.

### Reassembled desktop client

The Tauri app's host and resource tree passed the network-denied self-test.
The resource tree matched the PyInstaller output byte for byte. After
installing the same Build 32 harness into a disposable copy and applying an
ad hoc application signature, strict deep verification passed before and
after three WebKit launches. The offline self-test had already loaded the
extensions. This tests a fresh profile and two reopens, not first use of
uncached binaries on a customer's Mac.

| Client and phase | Host to ticket (s) | Navigation to editable (s) |
| --- | ---: | ---: |
| Build 32 distribution host, fresh profile | 0.622 | 8.656 |
| Build 32 distribution host, reopen 1 | 0.567 | 6.337 |
| Build 32 distribution host, reopen 2 | 0.593 | 6.376 |
| Local candidate, fresh profile | 0.084 | 3.913 |
| Local candidate, reopen 1 | 0.082 | 3.437 |
| Local candidate, reopen 2 | 0.074 | 3.241 |

The remaining time after the frame response was roughly two seconds.
Measure renderer startup independently before assigning that time to a
specific component. No production DMG, model or API performance result is
implied by these observations.

## Ready-model one-second budget

Freeze the cdb24c6 client, M2 Max, desktop runtime, 32K local fixture,
1440 × 950 WebKit, fresh profile and two reopens above. Compare a client
that lets users start a new message during workspace initialization. Time
from host process launch through verified text entry with a monotonic clock.
Do not restart the clock on navigation. Keep timing the full, authenticated
workspace editor separately. Require each observation below 1.000 seconds,
including the initial open. Record failures and input handoff errors. Check
Chinese text, cancellation, navigation, restored drafts and startup failure
independently. Never send a real completion during the diagnostic. Only a
signed client with a ready model can qualify for release. Neither an early
paint nor an enabled control without working input establishes readiness.

### Local results on b297381

On the same M2 Max, the cdb24c6 source baseline took 4.070, 3.175 and
3.197 s from navigation to the original editable workspace. Local source
with early composition accepted and read back multiline text in 0.243,
0.213 and 0.204 s from host spawn. The first implementation of IME event
handling failed all eight early-message tests. Explicit composition listeners
fixed those failures on both browser engines.

The final local Tauri package used the same previously installed harness, a
byte-compared static directory, an ad hoc signature, a successful offline
self-test and a headless WebKit page. The browser was ready before spawning
the host. The following times include the host launch and login exchange.
Use the unrounded measurements to decide pass or fail.

| Profile | Click, type, read back and enable Send (s) | Full editor from navigation (s) |
| --- | ---: | ---: |
| Fresh | 0.308283 | 3.156240 |
| Reopen 1 | 0.270396 | 2.962345 |
| Reopen 2 | 0.247627 | 2.953450 |

Independent multiline checks took 0.228, 0.218 and 0.209 s from host spawn
to text readback. Each queued message could be cancelled and transferred
without sending. A separate loopback reply fixture accepted a queued message
at 0.231 s. The request with all 40 tools reached the fixture at 3.218 s
from navigation, about 3.30 s from host spawn. An earlier check incorrectly
expected a single HTTP call and inspected only the final context item.
Manual Send and queued Send each produced one auxiliary call without tools
and one full request containing the exact test message. No live model ran.
The foreground input budget passes this diagnostic. Workspace initialization
still delays execution. The actual signed native launches, real-model response
and second Mac remain unqualified.

### Keep Server history on initial navigation

The full matrix rejected b297381. Deferring traces until a later refresh
broke five cases after switching immediately to Server (recorded calls,
history failures and daily drill-down). Restore the original fetch and
repeat with the same isolated setup. Host to typed input took 0.280253,
0.261089 and 0.246233 s. Navigation to the full editor took 3.266581,
2.995690 and 2.980638 s. All three multiline cancel and transfer checks
passed. One separate early submission was accepted at 0.243 s from host
spawn and the full request reached the fixture 3.218 s after navigation.
These are local fixture timings only. Do not publish a one-second claim
without independent signed native evidence.

## Revised ready-model release targets, 1 January 2027 UTC

The earlier [release checks](../project/release.md#full-acceptance-for-the-evonmaxinfer-transition)
use separate limits for actual input (under 0.500 s), full workspace
readiness (under 2.000 s) and send to first effective output (under 2.000 s).
One second for the full workspace remains an optimization goal. Keep all
original observations and verdicts above unchanged.

Replaying the three c238a5f WebKit fixture observations against these limits
gave input in 0.282, 0.248 and 0.234 s. The full workspace took 2.199,
1.959 and 1.921 s. The initial observation still fails. In separate source
checks a disposable file read through the early input took 2.367 s and a
second isolated host took 2.121 s to display a verified action. Submitting
after the workspace was ready took 0.147 s. These observations used a local
model responder, real Work UI and a disposable workspace on the M2 Max.
They do not qualify a signed app or measure live model latency. The next
optimization must account for the queue and startup together.

## First launch and reopen, 1 January 2027 UTC

For new captures with a running model, the full workspace must be usable
within 3.000 seconds on the first launch of each isolated profile. A new
host opening the same profile must take less than 2.000 seconds. Keep the
0.500-second input and 2.000-second first-output limits strict, including
queue time. Preserve every original verdict. A replay can check the rule
but cannot qualify a release.

Replaying the indexed 32K source-host samples with these limits accepts
2.365456 s fresh and 1.840639 / 1.824506 s on reopen. Their historical
judgments are unchanged. A separate M2 Max check exercised the capture
helper with WebKit, an isolated Python source launcher and a loopback
responder. Each profile had a fresh home and a second process in that
same home. The second process uses a new browser page. The launch probe
does not submit a message. The signed conversation tests use the reopened
host, with the early queued read still on a separate fresh host.

| Profile and phase | Host to ticket (s) | Input (s) | Full workspace (s) | Result |
| --- | ---: | ---: | ---: | --- |
| 64K fresh | 0.783798 | 0.981220 | 3.026881 | Failed both limits |
| 64K reopen | 0.070381 | 0.251443 | 1.830379 | Passed |
| 8K fresh | 0.076445 | 0.277965 | 1.867260 | Passed |
| 8K reopen | 0.064656 | 0.234998 | 1.831987 | Passed |

The 64K profile ran first. Its ticket alone exceeded the typing budget.
These single observations cannot distinguish source interpreter startup,
filesystem effects or profile differences. Inspect host startup separately
in the signed app. Timings above are rounded for display after grading.

## Client-only launch study, 1 January 2027 UTC

Use d62f10c as control. Compare concurrent independent startup reads,
removal of unnecessary startup imports and earlier loading of immutable
client resources. Identify any fixed waits before changing them. Keep the
same staged indexed harness, M2 Max, isolated loopback responder, WebKit
and disposable homes used above. Check 64K then 8K, each fresh and
reopened in another process and page. Repeat in reverse order to expose
order effects. Time ticket, input with verified text and full readiness
from spawn. Include a separate early queued and ready 32K read with
the same synthetic responder and verify the file action and tool count.
Keep every failure. Require each fresh full launch at most 3 s, reopen
under 2 s, input under 0.5 s and first verified action under 2 s including
queue. Keep changes only with correct behavior and lower typical waiting
time. Check startup failures, permission boundaries, history, restored
drafts and stale connections. Compare the packaged host separately and
record memory and storage overhead where measurable. Do not use fixture
results as signed qualification or as real model performance.

## Native follow-up, 1 January 2027 UTC

5b48464 local ad-hoc M2 Max control. Work verified via WebKit but native
fresh launches were 0.827 and 0.648 s. One reopen produced no verified
field. Test starting the supervised host during native initialization and
overlapping window setup with AppKit startup. Preserve process ownership,
the trusted loopback origin, menu actions, access and draft behavior.
Inspect previous-owner shutdown separately. Repeat both synthetic 64K
and 8K profiles on the real app with the PID-bound Swift accessibility
probe. Time from process spawn through editing and reading back a unique
draft, independently under 500 ms on fresh launch and immediate reopen.
Retain the complete workspace and correct action thresholds above.
Record misses, including unverified fields. No substitution of a
different form or a warmed app for the user interaction.

### Local decision and failed observations

On the M2 Max, with an isolated loopback responder in place of inference,
the packaged d62f10c control missed the reopening and queued action limits
(2.047–2.064 s and 2.137 s). A first prototype copying the native addon
into each new temporary directory took 4.65 s on first use. Rejected.
With the packaged addon loaded in place, 5b48464 met the WebKit gates.
Its separate native results are listed above.

Building the entire native window ahead of the event loop regressed under
load (1.577 s for the 64K fresh case). Starting just the host after the
builder was too late to reliably use the initial ticket. Two more trials
with that order had unverified reopens, including both 64K and 8K with
the duplicate default menu removed. An idle-listener wakeup alone did
not cover shutdown of a workspace already being prepared.

Start the host alongside the native shell, accept only its validated
ticket, and give a departing owner up to one second to release the lock
on contention only. A new launch is cancelled if the window has gone
away. The resulting local development app gave the following observations.
The second order used independent fresh homes. These are single samples
per cell with no inference, installer signature or performance claim.

| WebKit order | Profile | Input fresh / reopen (s) | Full fresh / reopen (s) |
| --- | --- | --- | --- |
| 1 | 64K | 0.255 / 0.216 | 1.925 / 1.881 |
| 1 | 8K | 0.245 / 0.265 | 1.934 / 1.902 |
| 2 | 8K | 0.267 / 0.230 | 1.968 / 1.912 |
| 2 | 64K | 0.240 / 0.232 | 1.936 / 1.903 |

Queued first verified 32K read took 1.862 s (2.681 s to completion).
After readiness it took 0.150 s (0.971 s to completion). Each used two
requests with all 40 tools. Under a tenth of a second of reopening margin
remains. Both orders passed using unrounded measurements.

| Native draft test | 64K fresh / reopen (s) | 8K fresh / reopen (s) |
| --- | --- | --- |
| First | 0.825 / 0.792 | 0.715 / 0.719 |
| Repeat | 0.663 / 0.707 | 0.767 / 0.724 |
| Relocated | 0.764 / 0.766 | 0.768 / 0.779 |

All native timings **failed** the 0.5 s requirement. An instrumented run
also saw a 1.439 s reopen. An earlier relocated run timed out once and
failed identity verification three times. The trace showed the observer
and NSRunningApplication used /private/tmp and /tmp for the same file.
Compare canonical paths, retaining PID and bundle checks. The relocated
row is a separate run with that correction. Next isolate native window
creation and WebKit process launch. Do not use browser results in place
of native measurements.

## Build 33 signed qualification decision

For the next signed candidate, accept each native launch that completes
the Accessibility draft round trip in under 1.000 s. The earlier diagnostic
verdicts stand. Measure fresh and repeat launches on the signed image at
full precision. Keep browser input below 0.500 s, fresh workspace at or
below 3.000 s, and both repeat workspace and first visible output below
2.000 s. A missing measurement still fails.
