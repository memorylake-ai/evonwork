# Cancel a background launch while the model is still preparing

## Prior result

The [idle stop check](20270102T105206Z-rust-idle-stop.md) protected active
requests after the gateway opened. Its next question concerned startup.
At 6da3c73 a registered fixture before the listener existed refused Disable.
The simulated login job stayed installed.

## First principles

Supported — A user on a 16 GiB Mac needs to stop owned work before it
consumes more resources. HTTP readiness can come much later than proof of
ownership. The fixture confirmed cancellation before a reader was needed
and separately checked the child PID after interrupting warmup.

## Occam

Supported — Leaving the controller tied to serving reproduced the failure.
Reuse one owner check, socket and admission gate across preparation and
serving. A second startup controller would need an atomic ownership handoff.
Reconsider that complexity only if supervision cannot span both phases.

## Pareto

Partial — A stuck launch prevents recovery regardless of decoding speed.
Reuse of the existing controller made this a bounded prerequisite for the
Settings integration. Frequency and resource savings on users' devices
remain unknown. Defer further low-level optimization.

## Decision rule

The archived plan requires one confirmed removal, no late listener, no
reader spawn on cancelled verification, one reaped child during warmup,
and no removal of a foreign or busy job. Require setup rejection to avoid
a retry loop while a serving worker failure retains recovery. The local
macOS launchd.plist(5) manual dated 30 July 2019 describes the nonzero
exit restart condition for SuccessfulExit set to false. Check the exit
contract with simulated registration. Hold distribution pending an
installed login test. Stop on any ownership or cleanup error.

## Results

One M2 Max 96 GiB development host with isolated homes and mock services.
One pre-listener Disable at baseline failed with zero unloads and one
registration remaining. One after the change succeeded with one unload
and zero registrations remaining. The held verifier returned late with
zero child starts and the port was reusable. During one mock warmup one
sleeping reader started and was reaped, with zero foreign unloads.
One active chat still refused Disable with zero unloads. Setup rejection
returned a fixed verification diagnostic and clean exit. Three ambiguous
inactive states were refused. A verified clean exit allowed removal and
explicit registration. Exit during registration did not count as success.

At a6c0924 the developer host digest matched all four copies. With an
empty PATH and networking denied the core passed, missing LTS failed,
then four storage and asset checks passed with staged resources. The five
login commands remained disabled. No Python runtime was present in the
development resources. Strict verification passed on the ad hoc copy.

The final 14 controller tests passed. The broader run passed 70 unit and
10 integration tests plus the separately executed Harness reconnect test.
Both native cases and all 13 WebKit cases passed. The standard screenshot
shows EVON_WORK_OK1, EVON_WORK_OK2 and the memory sidebar entry. The
two request records show saved counts 0 then 1 and identical 40-tool
lists. No save notification is visible in that image.

## Failures and limits

The baseline failure is preserved. The earlier 13 targeted cases overlap
the final 14 and the unit suite. One ignored Harness case ran separately.
The native update code still warns of an unused preferences parameter.
Tiny test files, an injected verification delay and a disposable child
cannot establish real shard cancellation latency or actual launchd retry
behavior. Unmeasured due to migration restrictions are 16 GiB hardware
behavior, inference, user wait, peak memory, swap, disk and energy cost.
No account job, release signing, installer qualification or publication.
The memory notification and Settings layout still require visual checks.

## Decision

Keep — Retain shared supervision in development only. Roll back the
lifecycle change if launch cancellation leaves a reader or a listener,
affects another job or interrupts an admitted answer.

## Next test

Can the desktop background preference reflect the verified service state
without launching a job when enabled? Use an isolated registration backend,
check that only the local owner can change it, reopen to verify persistence,
and require a refused busy Disable to retain the preference. Compare the
rendered Settings state to actual stored data and job counts. Keep the
feature disabled on any mismatch or absent installed-host evidence.

## Evidence

Source `a6c0924468ad33684a237835005dc8661cd26b45`

Development host SHA-256 `a47fbe3df8447e80003e57bac29d351f5ee6e0b161ff691740691d30db7cf863`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-start-before | `ba4ab7de2a152b46df2117a003201a70dbe46058a5bcad33f5d1b855f3ebf1ef` | 0 pass, 1 fail, 0 ignored, 0 measured, 66 filtered |
| ew-start-bundle | `a1b16a92f9b0b44d43a972670b5c199baa1b64db68effe8d88917f74cd866458` | No test totals |
| ew-start-check | `426e68e80fdf3a21ea3e48d62813594cf06a723df0f61c33512aefdea729a0da` | No test totals |
| ew-start-clippy | `a41051563a4cb5fc1b1bcdd9aa0ba28ca80f7736d629d90cc138218756e8e3a9` | No test totals |
| ew-start-final | `976fe02fde70e044988057290f684b1d067405ab8d539448bc1bf1f3cc64ba19` | 14 pass, 0 fail, 0 ignored, 0 measured, 56 filtered |
| ew-start-full | `5c692f2feb36941e165660ff1987a995be2bb5dc4bd73e9421bbccbdf01aa854` | 70 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-start-lint | `7fa15b07ce92e575b91ddd36c52e9cd0f9ebc361da66765f62cf4eb21d766f9b` | No test totals |
| ew-start-native | `53c2e1256f1dde9e6e3dc368a8734762a73a174f3cf4ca008fa5c6e98a72c54b` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-start-plan | `60edf83c80ebe89ef6dbe5967d4a12e71a2ab780550fee2e90007a2e749f6f50` | No test totals |
| ew-start-preflight | `02ab25392cf6ea8dcec8a8b829b002629b23066d94ae5fedc93b8b192b28d46a` | No test totals |
| ew-start-screens | `c1afeeaa225e69a687357c4caab926c3743a8e1c80cc1cfcfc320183d5996980` | No test totals |
| ew-start-target | `5167d38417168fb7619424461217af7ad85fbb6d38611dd8a942f3e9ce1ec2d7` | 13 pass, 0 fail, 0 ignored, 0 measured, 56 filtered |
| ew-start-tauri | `c2326eb3dc4198f29581191c744215b34a3763a1c52a66ed806befa799e467d7` | No test totals |
| ew-start-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-start-webkit | `d4fdf3ea9a4040c9d468958020d0ab78a4ee032570daac234b49fbffc6eadbcf` | 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
