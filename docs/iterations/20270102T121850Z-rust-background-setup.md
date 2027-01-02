# Honor background mode on the first reviewed setup

## Prior result

[Desktop Stop](20270102T120008Z-rust-desktop-stop.md) kept the saved
preference across an idle Stop and a subsequent Quick Start. Its next
test starts without a verified profile. On cd9a7fa a reviewed setup
with background mode enabled invoked the foreground hook once and made
zero login registrations. The probe deliberately rejected that hook.
This reproduced the wrong launch path. A normal foreground launch
might still have returned a usable foreground server.

## First principles

Supported — The user needs one running reader and a usable saved
profile. A registration proves neither. The login process must identify
the approving desktop before loading the reader. Check the actual stream
and fresh tool result on this same reader. Verify the runtime through
an authenticated request and compare it to the durable record. Try
replacing a correct tool receipt with an old one.

## Occam

Supported — Reuse the existing installation checks, service lock,
startup checks, Stop permission and SQLite publisher. A private
single-use Unix socket carries approval and a bounded check result.
Keep pending selection separate until the ready record, report and
verified profile commit together. Warming a second reader would
duplicate work on a constrained device. Marking the profile ready
early would require undoing a false success after a crash. The new
socket adds a disconnect case that still needs a recovery test.

## Pareto

Partial — The first attempt reproducibly ignored an explicit user
choice. Correct that before tuning an unmeasured wait. Using one
reader avoids a second launch by design. Frequency, time saved and
memory effects on a 16 GiB Mac remain unknown. Defer switching
between running profiles to a separate test with two identities.

## Decision rule

The pre-change plan requires one background registration, one reader,
zero foreground launches and readiness only on verified success. On
failure or Pause retain the profile and preference, release the reader
and port and leave no verified profile. Reject a changed review or
wrong desktop. Hold distribution and withdraw this route on a false
success, ambiguous ownership, duplicate reader or failed cleanup.

## Results

One Apple M2 Max with 96 GiB on macOS 26.6.2, Rust development build
25c5469. Each row used a separate temporary home, an injected controller,
a simulated login command and a real local subprocess serving synthetic
responses. The approved setup was a fixture with two 16 KiB files.
Each row recorded zero foreground calls, one registration, one reader
start and one unload including explicit Stop on success.

| Check | Job | Report | Verified profile | Reader lock and port reusable |
| --- | --- | --- | --- | --- |
| Fresh tool receipt | Ready | Pass | Yes | Yes |
| Replaced tool receipt | Failed | Fail | No | Yes |
| Pause during blocked stream | Cancelled | None | No | Yes |

The successful stream returned 42 across fragments and finished.
The two tool requests exercised read_ci_run with Q-104 and a new
receipt. The service summary identified the same background runtime
as the database. A new login selection matched the committed choice
with no pending trial. While the stream was held, a models request
received no response during the 80 ms probe and the ready record
was absent. All three retained the saved profile and preference.
A stale profile revision caused zero registrations. A different
expected peer PID and an absent controller both failed the handshake.

The offline Tauri development copy passed ad hoc signature and host
digest checks. Its resources contained no Python runtime or scripts.
The five production service actions stayed disabled. Work TTFT contract
lint, Clippy, 81 Rust unit tests, 10 console tests, two native tests,
13 WebKit tests and 127 shared UI checks passed. The initially ignored
packaged Harness and background WebKit tests each passed separately.

The separate Quick Start regression used previously reviewed profiles.
I inspected all seven Settings screenshots against HTTP status, stored
preference and registration counts. The switch stayed on through Stop
and relaunch. Two busy attempts displayed a wait notice and returned
409, then idle Disable showed offline with the switch off. Both readers
closed. The Work screenshot shows two synthetic answers and the memory
entry in the sidebar. Both requests had the same 40 tools and saved
counts of zero then one. No visible memory save notice appears in this
capture. The notice and Settings overlap in other layouts remain open.

## Failures and limits

The first two development attempts failed on the fresh case. The
second logged an unexpected EOF and a changed server. The reader
treated socket readiness after the handshake as a disconnect. The
locked Tokio 1.55.1 source in src/net/unix/stream.rs documents false
positive readiness. Waiting for a completed read during verification
resolved the observed case. The third attempt passed the three
scenarios. The final targeted run also covered stale review and bad
peers. Repeated runs share fixtures and are not independent samples.

The job and desktop share the test process. Only the substitute reader
runs in a child process. No real launchd changes, download, production
signing, installer, 16 GiB trial or inference. User wait, memory,
swap, energy and disk costs are unmeasured during isolated migration.
The setup path was exercised below the UI. First setup in the installed
application and recovery from a desktop crash remain unverified.

## Decision

Keep — Retain the reviewed background path behind the development
gate. Keep distribution blocked through lifecycle, installed app and
full acceptance checks. Revert this route if a failed approval can
leave a usable listener or a second reader.

## Next test

Disconnect the approving desktop after the handshake with worker
readiness held. Confirm the child exits promptly, the port and reader
lock are released, and a retry verifies exactly one new reader. If
startup continues waiting, observe loss of approval while preparing
the worker and drain it before allowing another launch.

## Evidence

Source `25c5469c38bc7517de352523145b671342808a2a`

Development host SHA-256 `86631fbfaa70e3ab5146ba87b73d3f40fdf3abee0353c017b6f3087421e8633a`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-setup-before | `d31babc5c8fa4d033de1fe0b4ec45ce7109578e494342b2781729523ac90e60c` | 0 pass, 1 fail, 0 ignored, 0 measured, 80 filtered |
| ew-setup-bundle | `bb9cbcce7bffb8009b8a39e5fda9337352c3eeb47f78ccf1b36d0c92e0f6a412` | No test totals |
| ew-setup-check | `a68a2c0ab8ad87db76fe9ce5966f85192f53de3a427f3e52d685363f50dbecd7` | No test totals |
| ew-setup-clippy | `a41051563a4cb5fc1b1bcdd9aa0ba28ca80f7736d629d90cc138218756e8e3a9` | No test totals |
| ew-setup-clippy1 | `19de3ee1f9eaa05b1036349a73491ac8b118e28851e991d6464b7399ad673884` | No test totals |
| ew-setup-ft1 | `1a1e536cb53e1d56bea135bcf4a2c67f3c03aa3c0ee81bc4933113de22d115fe` | 0 pass, 1 fail, 0 ignored, 0 measured, 80 filtered |
| ew-setup-ft2 | `9c8225dc8a8d5f0108646cefdf48a6d650a17800b97c1bddaf562f313d3d9ab6` | 0 pass, 1 fail, 0 ignored, 0 measured, 80 filtered |
| ew-setup-ft3 | `da6284e394679cad7fd55a15c3d4611f89fd01ec432053bd20c694fad9f89a60` | 1 pass, 0 fail, 0 ignored, 0 measured, 80 filtered |
| ew-setup-full | `ea96b794e9fd08464a257337a2282aaeda8eb31eba37af667900399fec57ded3` | 81 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-setup-layout | `017f23be15512c95190b7744544f445ebff4a1265a6f322a16034f36aaff42cd` | No test totals |
| ew-setup-native | `23405ac8fe15e3b55beb4f9529ad36fe8348644ca91563b7ebe20b43c76e4641` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-setup-plan | `7b46c5d91dfb7e3990f5233e55afc13f013afc8f928be43b55d520bdbd72ad9e` | No test totals |
| ew-setup-screens | `9c64669c50926d3da90f8769a8549eb4949459b08e5ed1878df73c8dc431491e` | No test totals |
| ew-setup-target | `e7c7cd5c736fc030d89bd66c8032ce43042f31c3742bef693601073b668a387b` | 2 pass, 0 fail, 0 ignored, 0 measured, 80 filtered |
| ew-setup-tauri | `aa4a68f06fdd6f3ff63dfe7dd40d072bad1bd48baa9cd7aff843540684c66c46` | No test totals |
| ew-setup-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-setup-webkit | `c965dd54a8dd832d2b097aba511e7ad99bd5653ece6a40576c85de3d3456cca0` | 1 pass, 0 fail, 0 ignored, 0 measured, 81 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
