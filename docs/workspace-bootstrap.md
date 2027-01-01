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
