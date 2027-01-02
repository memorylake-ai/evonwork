# Offer the saved profile when replacement registration fails

## Prior result

[Background recovery](20270102T133237Z-rust-background-restore.md)
brought A back when an authenticated reader for B failed verification.
The proposed next test stopped earlier. The controller refused B's
registration after A had exited. On 9689015 both an empty slot and a
competing registration produced the same ownership warning. A generic
Start could already recover A in the empty case.

## First principles

Supported — The user needs to know whether a working profile can be
brought back safely. The return code alone cannot establish that a
slot is free. Check for a definite rejection and an absent job, then
verify the failed operation, prior runtime cleanup, saved choice,
fingerprint, preferences and permission again under the service lock.
Check the new runtime through the local server and diagnostics. The
failed switch must remain visible in report history.

## Occam

Supported — Keep the existing setup page, startup endpoint, idle
stop and background availability checks. Bind the explicit retry to
the failed job. Leave ambiguous failures alone. A silent retry could
repeat a refusal, and another supervisor would add a second owner.
Consider more automation only if field data shows a safe transient
condition that needs no intervention.

## Pareto

Partial — A refused replacement leaves the server offline even when
the saved profile is usable. A single action at the point of failure
is a small change with a reproducible test. No deployment data shows
how often this happens or whether users previously found generic
Start. Avoid further visual variations after the failed check is
readable, actionable and verified.

## Decision rule

Repeat the initial refusal and competing registration on the same
fixture. Require zero automatic retries, no removal of a competing
job, exactly one explicit start after the refusal clears, a fresh A
at 32768 and a retained failure for B. Fail on any extra launch,
stale authorization, obscured action or discrepancy between the
WebKit view and the live controller. Keep ordinary background
switching disabled pending separate qualification.

## Results

One M2 Max with 96 GiB ran development source 655a5d6 in disposable
homes with two 16 KiB shards, a simulated registration controller,
local child processes and a loopback service. The baseline and final
API test each exercised one competing and one refused registration.
Counts include the original A and the failed attempt to register B.

| Case | Attempts before teardown | Removals before teardown | Outcome |
| --- | ---: | ---: | --- |
| Baseline competition | 2 | 1 | No recovery offer |
| Baseline refusal then generic Start | 3 | 1 | No offer, fresh A after explicit Start |
| Final competition | 2 | 1 | No offer, Start returned 409, competitor still loaded |
| Final refusal then guarded Start | 3 | 1 | A online, B failed |
| Final WebKit recovery | 3 | 1 | One click and one POST, HTTP 200 |

Five additional invalid requests each returned 409 in the final
recovery fixture. They used a stale job, a changed preferences
revision, a removed verification stamp, revoked permission and a
replayed job after Stop. The counters excluded an extra registration.
The new runtime differed from the original A. The attempted B had no
verification stamp and its failed report survived recovery.

The switch was submitted through the setup API. In WebKit at 1300 by
840 the refusal capture showed Server offline and a visible Start
previous profile beside Review and retry. The center hit test passed.
Expanding the failed check showed the same message as the job. The
resumed Settings capture showed Server online and a running context
of 32,768. The POST carried the exact failed job ID, the returned
runtime matched the local server and the pending job cleared. The
diagnostics API independently reported 32768.

The serial checks passed 86 Rust unit and 10 console tests. Two
WebKit integration tests and one Harness test ignored by default
passed in their dedicated runs. The separate WebKit suite passed
13 cases, native Rust passed two and the shared UI suite passed 127
with zero skips. Clippy and the Work TTFT contract check passed.
The four development host digests matched. Offline self-checks
passed with the staged resources and all five live service actions
remained gated.

## Failures and limits

The baseline failed the expected recovery offer assertion. The
targeted API test then passed. Three targeted WebKit runs passed
during layout review. The first repeated the failure in an open
report. The second grouped the actions and collapsed the check.
The third scoped the warning style to this refusal. The first
serial run on da61cb8 failed formatting on the status element.
Its independent checks passed. Formatting was corrected and the
checks rerun. A local evidence parser initially read nested trace
fields as click events. Restricting it to the top-level click
records accounted for all nine Settings events. The repeated
fixtures share hardware and are excluded from the final counts.

No physical login service, real inference, 16 GiB run, production
signature or installer qualification. Unmeasured — user time saved,
memory pressure, energy and real weight loading cost. A real
registration refusal may persist. The fixture explicitly cleared it
before the manual retry. The test covers recovery from a failed
job in the current desktop process.

## Decision

Keep — Retain the guarded manual action in the development client.
Remove the offer if a competing service can be displaced, a stale
job starts a reader or a restored server masks B's failed report.
Keep distribution disabled.

## Next test

Reopen the isolated desktop while a verified background profile
is running. Compare the toolbar and Profiles list to the actual
runtime. Exercise one confirmed switch to a second ready profile
and cancellation through WebKit. Require the new context only
after verification and no stop on cancel. If ownership or
confirmation cannot be established, keep the switch unavailable
and record the exact missing check.

## Evidence
Source `655a5d61b6107424505cdc4b5b9b2535324e0844`

Development host SHA-256 `c01cd33ba05753dff98474002be5d4b85711b0a7a4eea67b4ddb51850cc09688`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-register-before | `0ef1ba83f14db34a2a1578545cba6d54202abc4644d910b3d470fdb9892c038f` | 0 pass, 1 fail, 0 ignored, 0 measured, 86 filtered |
| ew-register-bundle | `706a49f0e7f73dbafc200de25a79c8bc9febd2f02994bdef5b2d6448e8854b41` | No test totals |
| ew-register-clippy | `e7f7b603b3e8c51f4a804705b58927c18dbb6b6d32344ca39219960d0febb1af` | No test totals |
| ew-register-full | `50d1279fff3759126a177c2b6ee794e0c13ed0eb0217c8f3eebdda600b1ade13` | 86 pass, 0 fail, 2 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-register-layout | `7de6b6cc6fd17c5387c37cd6dc35f512d1bc2c54875c3130cee6952b32b33fea` | No test totals |
| ew-register-native | `f2f7e0d64670fd9b1dac6f1c30e4b66803c707c61ce9155210c057f5b50c042b` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-register-plan | `7fdbacf6297b2b99185e3b8512587965d0c2c0702c1b218c866b3569eab6c26b` | No test totals |
| ew-register-preformat-bundle | `19b8b5e45244cbc4d156ec44ec595472c14567ef3ced3fb3d1203abcae8e7d7c` | No test totals |
| ew-register-preformat-clippy | `eac2d887e84b3e2d4b35f3ffec3a3520016b9abe66f477e1054960631b3dc7d7` | No test totals |
| ew-register-preformat-commit | `6754914ca4a198f073d53257b56497b471fc12b9f4af346ab3a67d646a9a6055` | No test totals |
| ew-register-preformat-full | `06260b74ae90b34ddcbef67312c09bf47efe63b54c0c20403a64ca2ddd0e19de` | 86 pass, 0 fail, 2 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-register-preformat-host | `0201e5932ac72c8eaa41f2d8d49e602e19d245894ae688ed4c6806a0e904852d` | No test totals |
| ew-register-preformat-layout | `1d957efc4fbc509739750752cd192245314d3de16afefb262bb23614c7ee586e` | No test totals |
| ew-register-preformat-native | `e8992267bee8fed7b07aaab60c7c368fe328b74105d4c84d90746576c75d6dd8` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-register-preformat-tauri | `7e098aa90c2c3061f12d9bb260f223350a25ea29d8645eae44a545278d448250` | No test totals |
| ew-register-preformat-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-register-preformat-webkit | `a16bf1ab366772cb86a6e99f76339d12f8d49f956e41c82d7e7beb7caf58b757` | 2 pass, 0 fail, 0 ignored, 0 measured, 86 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-register-screens | `f1d1e87f04ef2a24ba9d40d5646698a78e2f21a05f3d597846018517a96de477` | No test totals |
| ew-register-target | `4ac54d83ef76a61101c7427c7ae30214b5ebe1bf60ebd43d8c865fbe38aef808` | 1 pass, 0 fail, 0 ignored, 0 measured, 86 filtered |
| ew-register-tauri | `838918f4e82843780ed641f7334010602d6d2e1930dbf5a02978ec27b381e3a4` | No test totals |
| ew-register-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-register-ui1 | `787c87ac65c9f715326840ba09a47499d9d3b958a08e6442306e5f9a5182c97e` | 1 pass, 0 fail, 0 ignored, 0 measured, 87 filtered |
| ew-register-ui2 | `f0e996ba6b85803ebb4ff3ece6433008aedaea3b2d35e923403708bac7701729` | 1 pass, 0 fail, 0 ignored, 0 measured, 87 filtered |
| ew-register-ui3 | `ecef1a3a02fadb8bd71334a5ed9996034ed8027dcca1f3f9d08acec68f46e851` | 1 pass, 0 fail, 0 ignored, 0 measured, 87 filtered |
| ew-register-webkit | `371da5d5d2812f12fea209e2829981d05b9661e3fa19eb2cd5693b1b117421e3` | 2 pass, 0 fail, 0 ignored, 0 measured, 86 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
