# Keep background settings consistent with the local service

## Prior result

The [startup cancellation tests](20270102T111134Z-rust-login-start.md)
covered control before and after readiness. Their next test was the
desktop switch. At eb4e776 one enable request to the console handler
returned HTTP 404, left the preference unset and issued zero registrations.

## First principles

Supported — A user choosing the next startup mode must keep control of
a running task. Check the local owner's selection, the persisted choice
and the effect on the job independently. In the fixture a queued request
and a streaming response each prevented removal. A fresh console read
the saved setting without a control command on the workspace path.

## Occam

Supported — Use the existing Settings switch, service lock and stop
handshake. Enabling writes only the preference. Inspect the actual job
on explicit requests. Polling launchctl on every workspace open would
add a process and a possible timeout. A separate polling service needs
evidence that on-demand status fails to meet a user need.

## Pareto

Partial — The missing route blocked an entire control path. Fixing it
and preserving active work took precedence over small timing changes.
The first browser capture also exposed an incorrect engine update
recommendation. Fixing this specific case avoids a misleading recovery
step. Affected user counts, frequency and time saved are unknown.

## Decision rule

Require the selected local desktop owner, one boolean field, one write
per click, no bootstrap on enable and the same saved preference on reopen.
Refuse an unverified or busy stop and require one confirmed removal
after work drains. Check the switch, backing store, HTTP response,
registration and listener together. Preserve the distribution gate on
missing evidence. The plan amendment after screenshot review also requires
the correct status text for a known background service.

## Results

One M2 Max 96 GiB development machine with temporary homes and a fake
login controller. A single enable request now returned HTTP 200 and
saved true with zero registrations. Four non-owner or mismatched
connections, three malformed bodies, an unavailable controller and a
busy operation produced no registration or preference change. An
unrecognized job inspection left the enabled preference intact.

A test-only Rust console drove the shared WebKit interface at 1300 by
840. Each phase reopened the console in the same isolated home.

| Click | HTTP | Switch and stored state | Cumulative starts | Cumulative stops |
| --- | --- | --- | --- | --- |
| Enable | 200 | On | 0 | 0 |
| Disable with one queued request | 409 | On | 1 | 0 |
| Disable after queue drained | 200 | Off | 1 | 1 |

The fixture explicitly started the simulated job between the first
and second clicks. Each click sent one POST. The separate status read,
plist and database agreed. The port closed after the last click.
An independent active-stream case observed zero unload attempts and
received the retained content and final completion marker.

The first busy capture showed an engine update hint under the warning.
The second shows the active background service in the row and a visible
request warning with no update hint. The test now checks the text.

Final captures show offline with the switch on, online with the refusal
and switch on, then offline with the switch off. The mock profile review
between clicks selected 32768 context instead of the initial 65536.
The Rust run passed 72 unit and 10 console tests. Both ignored cases ran
separately and passed, including the Harness reconnect and login WebKit
case. The development app passed 13 WebKit scenarios and two native host
tests. The shared browser suite reported 127 passes, zero skips or errors.
The Work capture shows both fixture answers and the memory sidebar entry.
The two records show saved counts 0 and 1 with the same 40 tools.
A save notification is still visually unverified.

## Failures and limits

The initial missing route, a test compilation failure from a shadowed
request helper and the first misleading screenshot are archived. The
initial UI stamp rejected uncommitted sources after all 127 tests passed.
After committing, the input and report digests matched and rerunning the
stamp succeeded. This was a development check. No clean release suite ran.
Focused and full tests overlap. The three browser runs repeat the same
fixture. The existing native unused preferences warning remains.

The injected controller exists only in the test console. The ad hoc app
still blocks all five service commands. Its four host digests matched.
The WebKit fixture uses a simulated account job and a sleeping reader.
Unmeasured due to migration restrictions are actual login, inference,
latency, peak memory, swap, disk costs and behavior on a physical 16 GiB
Mac. Other Settings toast states still need layout review.

## Decision

Keep — Retain the controller and corrected guidance behind the desktop
lifecycle gate. Revert if selection changes permit unintended writes or
a refusal loses a request. No distribution or release.

## Next test

Does quick Start with a verified profile and enabled preference start
one isolated job and wait for authenticated readiness? Refuse an
unreviewed profile, stale owner or competing listener. Hold the mock
before readiness and cancel to verify cleanup. On mismatch keep the
desktop controller unavailable and fix the failed transition.

## Evidence

Source `d1d8cc1e324730b8c6276f94696bbdadaaf304bb`

Development host SHA-256 `38e12ddb8e9907bc0462417e23ad674faa01b282242cd4ab9ea23b7e76f778f5`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-pref-before | `a7d9ff80945378e793bb05ab5a818bceae86b9de8441df25d77176f126cbd36e` | 0 pass, 1 fail, 0 ignored, 0 measured, 70 filtered |
| ew-pref-bundle | `562558eee542fa2db41234747499cc85310950e516eea7f5cf00b681bb252a23` | No test totals |
| ew-pref-clippy | `fecede7c2157efe2f16c8c8b9dce94b0fb4dd384dca8207046c8bf7636eb0ffe` | No test totals |
| ew-pref-first | `e8c0ec3e8daef9568998c4d1c05b826eabf2735dfaab6d7c8cd81b9e2dcb3c87` | 1 pass, 0 fail, 0 ignored, 0 measured, 70 filtered |
| ew-pref-full | `47dddfac5c92372c623b040341daaa3a572ee2685be7940c4fc8d872f617a522` | 72 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-pref-inputs | `e3d3d8495dea5124c11128e67f5451d62130e296fbf040bd579abb9e7559ade6` | No test totals |
| ew-pref-layout | `81cd9cd5e8401bb201400f732e03540cf00d3f5b7c809a51b4babd4b962537b9` | No test totals |
| ew-pref-lint1 | `9898fd6fcc8626fbadd8609a51dc5841ab1a685935bde509f8fbf62c0a72209f` | No test totals |
| ew-pref-native | `a86bdf34e3bbe92ff11afa76893bd04aa4542b285ad41552117b8fe11beeb6f3` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-pref-plan | `dbcb0195e6f64fd27a539cf68d051106b035823c895d4257fc5c4eae4a87a38e` | No test totals |
| ew-pref-screens | `f0e63977543912f00bdd72e4e6350639a516d0165443b165345a3dc07d8b24f3` | No test totals |
| ew-pref-stamp | `de75afc510ad3fbe078fd93749d7871e4b7b54b032d8c29382327611216fda25` | No test totals |
| ew-pref-target | `dee9ca0145fbb732ed32a6e0499d377d06fa94e5767c9fb0c7ddc3b762ea4354` | No test totals |
| ew-pref-target2 | `6d6115b5c8b0aa62ad1479c73560d5277f9a351fec01733610eaaeb3e0c91ce8` | 16 pass, 0 fail, 0 ignored, 0 measured, 56 filtered |
| ew-pref-tauri | `13f8aa18c4f9bf8cd08e299d2b2d045e1d110041a51e8efb47ce58bfb60fb028` | No test totals |
| ew-pref-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-pref-ui1 | `96384e71f7920e8270acc2042a7563b8ec11ec21eb78bd66ab9d1ce7bec2396e` | 1 pass, 0 fail, 0 ignored, 0 measured, 72 filtered |
| ew-pref-ui2 | `2a29bbd253f52a209d5550051dfd8906d60e7b1ec1e89004fe4fe85d2f7b4709` | 1 pass, 0 fail, 0 ignored, 0 measured, 72 filtered |
| ew-pref-webkit | `afdabc8466dcf62fe250336ab69e862b11ce024c031ce32e0d31ffe0048f25a6` | 1 pass, 0 fail, 0 ignored, 0 measured, 72 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
