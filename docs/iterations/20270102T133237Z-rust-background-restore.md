# Bring the previous profile back after a failed background check

## Prior result

[Reviewed background switch](20270102T131923Z-rust-background-switch.md)
left a confirmed failure. After B sent the wrong ticket, A still had
a saved ready record but no process was serving it. Repeating that
case on 4c1474c found two registrations, a stored registration fingerprint
for B and no cleanup marker matching B. The desktop had no proof that
it could safely load another reader.

## First principles

Supported — A user who approved a switch needs a working server if
verification fails. A correct text stream cannot rescue a tool check
for the wrong ticket. Require the exact failed reader to be reaped,
the listener released, the service removed and authority to start
still present. Check the replacement against the original settings
and a fresh live runtime. Record the failed switch even on recovery.

## Occam

Supported — Keep the existing idle stop, setup report, approved
selection digest, registration transaction and Quick Start readiness
probe. Record cleanup at the point the failed verification closes its
worker. The desktop keeps the lock through registration and releases it
before waiting on login. A second supervisor would require another
owner. Retrying the rejected profile could repeat the same failure.

## Pareto

Partial — Failure disables all work on that server. The reproducible
case has a narrow recovery signal, an explicit rejection from the
authenticated trial. It can use the existing profile with one
additional launch. Frequency in deployed builds and the cost of
reloading real weights are unknown. Silence and startup timeouts
remain outside this recovery path.

## Decision rule

Compare the same A to B switch before and after. Require exactly one
restored A after an explicit failure of B with unchanged authority.
Demand a fresh runtime and context 32768. Keep B unverified and its
report failed. Block recovery on settings or selection changes,
revoked permission or missing cleanup proof. Reject duplicate launches,
overlapping readers and success inferred from registration alone.

## Results

One M2 Max with 96 GiB ran Rust development source 4b49af9 with
temporary homes, two 16 KiB fixture shards, a fake job controller
and local child processes. A starts as a sleeping worker fixture.
The launch counter below includes the initial registration of A.
The child start file counts only the subsequent test readers.
The final targeted test used one home per case.

| Scenario | Registrations | New reader starts | Outcome before test teardown |
| --- | ---: | ---: | --- |
| Baseline wrong ticket | 2 | 1 | A offline, review still names B |
| Valid B | 2 | 1 | B online at 16384, replay refused |
| Wrong ticket | 3 | 2 | A online at 32768, B failed |
| Revision changed during unload | 2 | 1 | No recovery |
| Selection replaced during unload | 2 | 1 | No recovery |
| Background permission disabled | 2 | 1 | No recovery, disabled preference retained |
| Cleanup marker still names A | 2 | 1 | No recovery despite a free port |

The negative fixture returns 42 in the stream and requests Q-218
instead of Q-104. The test held the second removal while inspecting
B's selection and review. The stale marker case suppressed the
candidate cleanup write in the disposable database. Even with the
child gone and the port available the controller refused to launch.
The successful recovery matched A's original selection, required a
cleared pending trial, verified a runtime distinct from both prior IDs,
and compared diagnostics with the 32768 launch input. The failed
report remained in storage and B had no verification stamp. Two
removals preceded the final explicit Stop. After Stop the test could
reacquire the reader lock and bind the same port.

The serial regression passed 85 Rust unit tests and 10 console
tests. Both tests ignored by default passed separately, one with
the packaged Harness and the other with the WebKit login controller.
Two native tests, 13 WebKit cases, 127 shared UI checks, Clippy and
the Work TTFT contract lint passed. The four host digests matched
and the offline ad hoc app gated all five real login actions.

The separate Settings regression captures at 1300 by 840 showed
EVON-SRV-019 with a visible Start engine button and then an online
server at 65,536 tokens. Its trace verified one explicit retry,
revision 8 and the new runtime. This covers the earlier manual
retry only. Background profile recovery was exercised at the API.

## Failures and limits

The baseline failed as expected. The first implementation test read
the selection immediately after the fake controller reported a
registration. That signal precedes the database commit. The assertion
saw a different digest. The fixture now waits at the same service lock
as login and still requires a running job before readiness. The first
intermediate log was overwritten during expansion. A terminal excerpt
preserves its failed assertion and totals. The four, five and six
scenario runs then passed. These runs share fixtures and hardware.

No live login service, inference, production signing, installer test
or 16 GiB run. Unmeasured — response time, memory pressure, I/O and
energy during an actual reload. Recovery on cancellation, process
loss or registration failure is unverified. No claim of UI support
for the new switch or of a change in real task success rate.

## Decision

Keep — Retain one recovery attempt for authenticated rejection only.
Keep the normal background switch gate and distribution disabled.
Withdraw automatic recovery if authority changes, stale cleanup permits
a start, or a rejected candidate appears as verified.

## Next test

Refuse replacement registration after A has exited, before B connects.
Check whether the user can recover A through a single explicit Start
without reconfiguring it. Verify that a competing registration cannot
be stopped or treated as a clean failure. Inspect the retry guidance
and actual runtime together before enabling any new desktop action.

## Evidence
Source `4b49af9e5a7d70243ed473f8ea9f8835e0784b8f`

Development host SHA-256 `711f421e2106fbcc60a30dea25b0124d1a914b53cc219757b43bb18bde920945`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-restore-before | `b8c898204fc66d69f6267785f0ad048ffe9d1fcd8bceebe7c262a87ec2adf388` | 0 pass, 1 fail, 0 ignored, 0 measured, 85 filtered |
| ew-restore-bundle | `4a5810356f310a62841315ec1c8de6fbe2c7fd81d077203bd542d99d15292acc` | No test totals |
| ew-restore-clippy | `c2480b004b013020109d42d5f325e32c1e5296bc689b76bba1a569f168f0dbee` | No test totals |
| ew-restore-first-attempt | `21357c59cbb00c8bd6dd97891228f476154225257b1019bdeebbdb271429ee08` | 0 pass, 1 fail, 0 ignored, 0 measured, 85 filtered |
| ew-restore-full | `c93a1c42334301d1b4b3eb578f722086366e444a3c0867a481c90adcccba945c` | 85 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-restore-layout | `5fc980ce00b279179b004bef82284aaa0abd6cd28f796a55a295b799546b8f42` | No test totals |
| ew-restore-lock | `5e82529f20fe7092b2ba67abed45e981128258187e4b0bdbbf8560c548586aec` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered |
| ew-restore-native | `deea0ba9f189dd276487d0f4fc2ae1adca6cfb77db00e1bae4861a513ff7c1e2` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-restore-plan | `27309b329432d9e1d152b2887c5bd2a77ffecea265ad6eb750b806cde1cf8a45` | No test totals |
| ew-restore-proof | `e8d67622106b47aff3f9386934ff54908a62d392871dbc641fd83b1854c1a947` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered |
| ew-restore-screens | `845453700f1ad4cac5952c634c106ea7c84636b04d4247576ba1e6960240f63a` | No test totals |
| ew-restore-target | `2e098c1c02e27e0031f3042eaebd1a094e0cb844155db9bd77583605aac2d817` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered |
| ew-restore-tauri | `09701a8c4a49a4dee6c5fc0a537a7ae7be9d56bfae3f305ccdb7c57ac528e06a` | No test totals |
| ew-restore-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-restore-webkit | `5cd819860ef1e9b0a5c8ebd81f1e30ed1714016f71fe9bdba7818faf709ed029` | 1 pass, 0 fail, 0 ignored, 0 measured, 85 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
