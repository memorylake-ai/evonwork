# Full Work startup experiment, 2027-01-01 UTC

Control is 194b3c2 with the pinned Build 32 harness, source console, disposable
0700 home, 32K loopback model fixture, no inference and no external tools.
Use the M2 Max, 1440 × 950 WebKit, a new profile and two process reopens.
Keep a separate warm worker/second view diagnostic if needed. Time from host
spawn through authenticated workspace, visible enabled native conversation
editor, workspace picker and tool controls. Measure the WebKit lifecycle,
gateway, script load and startup requests with no prompt or secret logging.
Record the actual input and arrival of a single Standard request at an
isolated loopback responder separately. Preserve startup and send failures.

Compare prebuilt static resources or concurrent loading against the same control.
Prefer eliminating repeated work to deferring it. Reject a change that modifies
the 40-tool session, loses history, mounts an unauthenticated editor or changes
the selected model. Retain an intermediate optimization if it reduces median
full readiness by at least 15% with no slower initial observation. Require
every full launch below 1.000 s before claiming success. Gate actual production
performance separately on signed machines with a running model, including
fresh launch and reopen. Never count an early draft or queued submission.

## Renderer probe and matched check

The initial control (existing staged tree) took 3.68747, 2.87456 and
2.86740 s. Moving script execution into the page head shifted a roughly
one-second stall to after mount. WebKit samples and RegExp traces located
synchronous Shiki tokenization on a startup timer. Removing the timer and
sample tokenizations in a new filesystem clone took 5.23257, 1.90163 and
1.90338 s. The first observation failed the decision rule. The gateway alone
took 3.6573 s from navigation in that observation, compared with 1.9455 s
on the existing installation. The first use of the copy is a confounder.
One queued multiline request arrived with 40 tools, with a separate title
request. No real model was used.

Repeat using identical staging for both sides. Create two fresh local clones
of the pinned distribution before either launch. Use a new home and two
reopens each, candidate first, then control. Retain the same decision
threshold. Also check initialization on a real TypeScript code fence,
and measure a new authenticated view while the workspace process is live.
These are independent diagnostics. Do not substitute them for cold launches.

## Matched results on the M2 Max

Seconds from source host spawn through the full editor, workspace selector
and Send control, without entering text. The renderer assets were the same
apart from the reviewed highlighting change.

| Condition | First launch | Reopen 1 | Reopen 2 |
| --- | ---: | ---: | ---: |
| Unmodified clone | 5.39215 | 2.92207 | 2.86340 |
| On-demand highlighting | 4.74686 | 1.94535 | 1.93535 |

Keep the intermediate change. The median fell by 33.4% with a faster initial
observation. All full launches missed the target. A separate WebKit send
returned a rendered TypeScript block with three computed span colors and
exactly one 40-tool request. The first real code block may now pay the
highlighter initialization cost. A separate same-host page reload with the
authenticated workspace still running took 0.33506, 0.35550 and 0.32387 s.
These reloads reuse the process, home and browser. They cannot establish
cold launch performance.

The stricter capture also requires the access and model selectors and the
outer typing check. Assertion-based polling gave 2.737, 2.264 and 2.275 s.
Checking for panel removal on animation frames gave 2.199, 1.959 and
1.921 s with input at 0.282, 0.248 and 0.234 s. All six strict observations
failed. Record the full precision timings in the capture. The next question
is how much of the new process initialization can be prepared during
packaging without starting a user's plugins, saving credentials or retaining
a workspace after exit. No inference, signed installer or public speed claim.

## Reducing the time to usable Work, 2027-01-01 UTC

Start from ebb9df7. Keep the pinned web harness, source host, new isolated
home, local 32K model fixture, M2 Max, WebKit viewport and full controls
above. Use the same previously staged files for both sides. Record three
process starts (fresh home then two reopens) and separately submit a queued
read and a ready read with verified tool receipts. No performance claim
about inference or a new installation can be made from these observations.

Remove competing local title requests, rely on the existing first-message
title, and align on-demand Office instructions with the shipped libraries.
Require the same Standard tools, correct file receipt and no extra inference
request. Explore preloading, independent I/O and precompiled immutable
resources. Measure cold and repeat time separately including the first fill
and size of any cache. Reject cached user data, runtime permission changes,
unbounded memory or slower typical readiness. Preserve all misses. Current
targets supersede older thresholds above. Require input under 0.500 s,
complete workspace under 2.000 s and send through visible verified output
under 2.000 s separately, including queued time. No first-run install,
registration or model request just to prepare the workspace.
