# Inspect a local IQ1 setup before downloading weights

## Prior result

The [live check iteration](20270102T045835Z-running-engine.md) left the
offline path unimplemented. This round clicked Run preflight in Self-check,
reopened the host and checked the report, then ran preflight again through
Model setup. The earlier live check still requires a separate explicit action.

## First principles

Supported — A user needs to know whether memory limits and available
storage permit setup before committing to the IQ1 download. Both actions
now inspect configuration and file metadata offline. The process fixture
saw zero generation requests, no model directory, no queued transfer and
no quick-start record. The UI marked both inference checks skipped.

## Occam

Supported — Reuse the signed catalog review, launch limit checks and local
ten-report history. A short SQLite write transaction protects the shared
history against concurrent appends. Leaving the actions unwired provides no
diagnosis. Rehashing all installed weights for every preflight would require
reading their full contents. Keep that check at startup unless evidence of
undetected damage justifies a separate explicit integrity scan.

## Pareto

Partial — One missing handler affected two visible actions and prevented
any offline report. It was possible to test both in one isolated browser
scenario without waiting for real weights. This makes the change a higher
priority than more diagnostic fields. Incident frequency and the fraction
of users who would avoid a failed setup are unknown.

## Decision rule

At 1b18109 the Rust route table had neither preflight POST endpoint.
This baseline comes from source inspection. Require both real WebKit
actions to create separate configuration reports, persistence across a
host restart, no rejected HTTP responses from the console, no live badge,
no downloads, no model calls and no activation. Reject a custom payload
on the saved-profile route. Retain no caller-provided paths in history.
Revert the handlers if they trigger work or misrepresent live verification.

## Results

Apple M2 Max 96 GiB, Rust 0.12.0 development host, temporary homes and
loopback fixtures. One WebKit scenario with two host launches retained
one report after reopening and two after the second click. No unexpected
fixture requests, model directory, queued downloads or saved ready profile
were observed. The console case rejected two malformed requests and
retained three redacted reports. An 8 GiB proposed budget failed. The
saved-profile case applied an edited 8 GiB Metal limit and 8,192-token
context without changing the stored successful launch.

The prior development suite had 24 unit, 5 console, 1 packaged Harness
and 3 WebKit passes. The final suite had 25 unit, 6 console, 1 packaged
Harness and 4 WebKit passes. The three additional cases cover saved
limits, console behavior and both UI actions. The Harness case was
ignored in the ordinary suite and ran separately with six tests filtered.
Separately, make ui-lint passed 127 checks in the shared UI suite
with zero failures or skips. It also ran the native toolbar, menu and
update highlights tests. These checks use development fixtures and
do not represent 127 tests against the new Rust host.

## Failures and limits

The first WebKit run passed 3 of 4. The test targeted an overview action
instead of the sidebar navigation button. After fixing the selector, the
second run passed 3 of 4 because the fixture expected hexadecimal IDs.
The Rust host issues 22-character URL-safe IDs. With the correct assertion
the third run passed all four on the same host binary. These are test
corrections. The product code did not change between attempts.

The check does not establish file integrity or inference quality. The
hardware was not a physical 16 GiB Mac. Latency, memory use, swap, disk
savings and adoption are unmeasured. No model or paid inference was used.
No distribution image was created.

## Decision

Keep on the Rust development branch. No release approval follows from
these fixtures. Revisit if a displayed report diverges from launch limits
or a check creates a download or an activation record.

## Next test

Model setup already promises a startup report. Use the isolated reader to
complete a reviewed startup, then inject a stale tool receipt on a switch.
Require a durable, matching startup report on success, a failure report
on the failed attempt, and no verification link for an untested restored
worker. If state and history diverge, fix the publication transaction
before expanding coverage.

## Evidence

Source `1dd80f6160956538e833a14d5d13fdde0c4f4917`

Development host SHA-256 `496732bfd572a52c924f2110bcdf62764aee2cf77d49a3feaee9277ce6ca62af`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-preflight-all | `332c5c125668a6602c2479e5a0fa1c2c2f9138f66210d60f9f763c1b35000ff9` | 25 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 6 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 6 filtered |
| ew-preflight-dev | `019d20b782bcd74c47c574518c54d85c2382ed53a68ff8f28c4650c2f2fac418` | No test totals |
| ew-preflight-initial | `6ca911eb8ab32329b093dc92986c0a7c231b988db5a8f46abadbb0b5af6ed9a6` | No test totals |
| ew-preflight-journal | `7f9960d7ce573955f3967eb98b1b44a02acc7650dce1a079c0fa568dc2beb11f` | 5/5 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-preflight-plan | `b4c715d16da04da21053010dbc4d970e2c2a2b7fcd6fb14d2ac5de12de78d5d5` | No test totals |
| ew-preflight-ui | `60289969c4e6f08f264a08b36e3e4b67fa7b144feb78d03a26fcbf825d145434` | No test totals |
| ew-preflight-ui-passed.json | `c7f83d430214692bf6a93ed97d2a878c98b2e21f1e8d065fa0e175b406d79d17` | No test totals |
| ew-preflight-ui-tests.xml | `6a308ef78299eb1dda1b96acc35660f319ba61cb03dbe39c0b1f323646f0d4fe` | No test totals |
| ew-preflight-webkit | `f850a64c1131f4e76ada01f7904be4701880b2adb3a3ca1577eba4aafef0578a` | 3/4 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-preflight-webkit2 | `fea5b222a9fd877c2fd6958f89afc2592f11e89a35288e57f8f1b4a35762a69a` | 3/4 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-preflight-webkit3 | `79822df043f9359aa9f0757038b8f18d67321eba4299f9474f8c3ef4856562df` | 4/4 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
