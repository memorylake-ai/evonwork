# Free the reader when the approving desktop disappears

## Prior result

[First background setup](20270102T121850Z-rust-background-setup.md)
rejected a missing desktop before launch and a stale tool receipt
after warmup. Its open question was a disconnect between these checks.
On 8e3ad63 the test gave approval, waited for the substitute reader
to start with readiness held, then closed the desktop connection.
The login task was still pending and the port still bound at the
three-second test deadline. The test interrupted it for cleanup.

## First principles

Supported — On a memory-constrained Mac, a cancelled first attempt
must relinquish its single reader before another can start. A visible
failure message alone cannot establish that. Require the old process
to be gone, the file lock and port to be reusable, and the approval
to be unusable. Retry in the same private home and check the runtime
that answers the authenticated service request.

## Occam

Supported — Wait for an actual byte or closure on the existing silent
approval socket alongside each cancellable startup phase. Signal the
existing manager and await the pending work to let it reap its child.
This reuses the service Stop pattern and the previous Tokio 1.55.1
readiness finding. Dropping the launch future could return before
child cleanup. A polling process would add a timer and another owner
of the startup lifecycle. Launch without a pending review continues
directly through the original work.

## Pareto

Partial — One lost approval blocked a whole attempt and occupied the
port. The same small guard also covers cancellation during file checks.
This took priority over optimizing successful launches. Frequency,
energy impact and the proportion of affected users are unknown.

## Decision rule

Close the reviewing socket during a blocked reader handshake and
separately while preparation is held. Require completion within the
three-second fixture deadline and zero live readers after each loss.
Preserve the profile and preference, publish no ready record or report,
reject stale approval and allow one new reader per reviewed retry.
Reject a change that permits overlapping readers, premature readiness,
lost state or unconfirmed cleanup. Keep the release gate closed.

## Results

One Apple M2 Max with 96 GiB, Rust development source afff226. One
temporary home per row, a temporary Unix socket, simulated login
commands and local subprocesses using two 16 KiB placeholder shards.

| Lost approval during | Starts before loss | Live after cleanup | Additional starts on retry | Ready reports after retry |
| --- | --- | --- | --- | --- |
| Held readiness | 1 | 0 | 1 | 1 |
| Held preparation | 0 | 0 | 1 | 1 |

Both login tasks returned within the fixture deadline. The warmup
case checked the original PID for ESRCH and acquired the reader lock.
The preparation case saw no start marker. Both rebound the port,
checked that the control socket disappeared, and rejected reuse of
the prior pending approval. Neither recorded readiness or a report
on disconnect. The stored choice and enabled preference survived.

The test simulated the clean exit in the job listing before each retry.
Both retries checked a fresh synthetic stream and tool receipt,
matched the authenticated runtime to the saved record and cleared
the trial. The reader held an exclusive lock during its lifetime.
Each row had two registrations, two removals including the final
explicit Stop, and zero foreground preparations. The unchanged success,
bad receipt, Pause and invalid review controls retained their outcomes.

Clippy, Work TTFT contract lint, 81 core tests, 10 console tests,
two native tests and 13 WebKit tests passed. Both tests marked
ignored by the default Rust run passed in their dedicated packaged
Harness and background WebKit runs. The ad hoc development app
passed offline checks and signature verification. Host digests
matched across all four copies and the five distribution service
commands remained disabled. The native build still warned about an
unused preferences parameter in the software update stub.

The separate WebKit regression recorded seven Settings actions with
five unique images. Start and relaunch had identical PNG digests, as
did both busy refusals. I checked the five images against the stored
preference and HTTP log. Stop left the switch on, both busy operations
returned 409 with a wait notice, and idle Disable switched it off.
The controller recorded two distinct runtimes and two removals.
Work displayed a save notice and Undo under the first synthetic answer.
The two requests carried the same 40 tools and saved counts of zero
then one. The previous capture lacked that notice. Its reliability
remains open. The disconnect checks ran below the UI.

## Failures and limits

The baseline failed the warmup probe and stopped before the preparation
case. No pre-change result for preparation. The first corrected probe,
the final probe with replay and profile checks and the full suite share
fixtures. Repetitions do not add independent samples. The three-second
limit is a test timeout for a simulated failure. User wait time, swap,
memory peak, energy and disk cost remain unmeasured. The blocked
preparation used an injected future, with no multi-gigabyte hash.
The approving socket and login task shared a test process. A real
app crash, launchd, production package, inference and 16 GiB hardware
remain unverified. This change touched engine lifecycle code only.
The shared UI gate and complete release suite were not run this round.

## Decision

Keep — The development path released the reader and allowed a new
review in both controlled cases. Leave distribution disabled. Revert
the guard on a cleanup regression or interruption of a committed login.

## Next test

Request Restart for a reviewed idle background runtime with unchanged
settings. Check the old process exits before one replacement appears
and the authenticated runtime changes. A queued request, stale ID
or changed revision must cause zero unloads. If only the foreground
owner can restart, reuse the background ownership, Stop and verified
start checks before exposing the action.

## Evidence

Source `afff226be3d1ca9522d918a4d7fcc5c621fd22a3`

Development host SHA-256 `2cdadadf27910a7b9fe6d46d26135bc9d26c60a360831fb5de2c4d851d33b876`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-disconnect-before | `ce7f8b8ab8e140534b25ebe5040aeeca13b97f4c3d814b790fb825348c3b5c27` | 1 pass, 1 fail, 0 ignored, 0 measured, 80 filtered |
| ew-disconnect-bundle | `71830bac97fe45fca5887e0fbd7c7de8b67cd876245f3e6db3c9e04054ba2e43` | No test totals |
| ew-disconnect-clippy | `178c13ca842793d03b6b76edcd842cc578fc9f57fe3e560072644bfc6d922a36` | No test totals |
| ew-disconnect-clippy1 | `d1962426534c5d51955d7fa699c69096ce4b1be3828e7f6832d36ddc98907a85` | No test totals |
| ew-disconnect-ft1 | `a4689c71e5f4cac5debf353c6d64c85dc48fd40c91b05ec81e0fd5aa0efdd9ab` | 2 pass, 0 fail, 0 ignored, 0 measured, 80 filtered |
| ew-disconnect-full | `a01f4632a40c4af79a315db60139351c460a0f2b1d989fea330f0a1d483aca47` | 81 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-disconnect-native | `a86bdf34e3bbe92ff11afa76893bd04aa4542b285ad41552117b8fe11beeb6f3` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-disconnect-plan | `75d2b8998d924d94a34f0abc243df34eeb87022aca38d761276af0ac5af938ea` | No test totals |
| ew-disconnect-screens | `2b40424e9d339b7c8050e1afde71ac80cab3d96adf4d14f46be9709aa6a346c0` | No test totals |
| ew-disconnect-target | `4f673bba2d788b7e6226a75ea323b71a3468f2a313f9b94406ce6db4beaada9a` | 2 pass, 0 fail, 0 ignored, 0 measured, 80 filtered |
| ew-disconnect-tauri | `1cd5bc726d621bc38505fd106e2bfde453d1287f4aea084201bbe3ef1e048ec1` | No test totals |
| ew-disconnect-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-disconnect-webkit | `0a147d9516502cf2a31a27903e093eb6b587fa109096eb30f885d13e53776ab8` | 1 pass, 0 fail, 0 ignored, 0 measured, 81 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
