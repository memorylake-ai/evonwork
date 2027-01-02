# EvonWork Rust host

This development target runs the existing macOS window, WebKit and packaged
Node Harness. Rust owns the console, session and gateway processes. The
development bundle excludes the production Python runtime and Office extensions.
It cannot replace a signed release.

## Native host staging

The desktop builder compiles this crate with its locked dependencies.
Use the host-only build from the repository root on Apple silicon.

```sh
uv run --locked --group desktop python scripts/build_desktop.py --host-only
```

The builder tests a temporary copy with an empty PATH before replacing
the Tauri resource. The core-selftest checks embedded Work and Server
assets, datasets, memory and the reviewed model catalog. The full
selftest also checks the external LTS worker and weights manifest in
release builds. Run it on the assembled app. The host-only check cannot
qualify an installer.

The desktop stager takes only the verified native files, notices and
weight catalog from the engine packaging inputs. The evidence copy of
the catalog is under `local-engine/libexec/evonmaxinfer`. The host verifies
its embedded catalog independently. The installed test controller on the
paired Mac carries its own test dependencies outside the app. Refresh
that controller before qualifying a new image.

The Office and generated-script interpreter remains under
`local-engine/python` with no path hook to application sources. Work
prefers its bin directory after the Harness tools when the packaged
interpreter and python3 link resolve inside the app. A core-only
development build can open Work without this directory. Distribution
checks require the extension, offline document round trips and grading.

## Standalone local API

The staged evoninfer-client-host now accepts the foreground serve command
for an existing, verified IQ1 installation. Supply --gguf with the absolute
release directory, --gguf-release iq1-research-v1 and an unused --port.
It also accepts --no-draft, --context, --max-tokens, --effort, --slots 1,
--total-mib and --idle-seconds. Both paths share the LTS budget,
worker verification, evonwork preset and authenticated HTTP gateway.
No download or model substitution occurs.

Use a private EVONINFER_HOME and an EVONINFER_API_KEY from the caller
or let the host manage api.key. A remote API URL is rejected. Only IPv4
loopback is bound. Wait for authenticated model discovery before sending
requests. Stop the foreground service with SIGINT or SIGTERM. The desktop
cannot restart this separate process.

The Mac app exposes local-engine/evoninfer and local-engine/nanoagent
as relative links to its single Rust host. Both commands locate the
bundled LTS and Harness from the resolved host path. The builder checks
both aliases against the host digest and refreshes their entries in
SHA256SUMS after code signing. The offline app check exercises selftest
and a rejected serve invocation with an empty PATH. The standalone
archive built by package_engine.py is separate and still uses Python.
The Rust login-service feature is off in default and distribution builds.
The Settings switch is wired to the Rust controller in the isolated
desktop fixture. Installed builds keep it hidden until desktop Start,
Stop and recovery can manage login jobs and pass installed Mac tests.

The workspace snapshot reads only the preference and local ownership.
It never waits on launchctl. An explicit GET /api/engine/background
inspects the job. POST accepts only a boolean enabled field from a
desktop session using the selected local owner file. Enabling saves the
preference for the next start without installing a job. Disabling
requires confirmed removal before clearing it. A busy service keeps
the switch on. Registration and readiness are separate checks.

When enabled in the fixture, Quick Start waits for the registered PID
and private socket to confirm a live reader for the reviewed profile.
It never falls back to another foreground reader. A verified Disable
during startup cancels the wait after removal is confirmed.

The rust-work-webkit target runs an additional Rust test console with
a private home and a fake control command supplied by the test binary.
It enables background mode, starts a reviewed profile and clicks Stop
with a queued request, then again after the queue drains. Stop requires
the selected owner and runtime, verifies removal and port release, and
keeps the next-start preference. The test reopens the console, starts
a second runtime and changes the context from 32,768 to 65,536 tokens
using Save and restart. The next restart fails during verification.
The test checks the offline status and clicks Start engine in the error
panel without leaving Settings. It compares the new runtime, saved
context and review, then tries Disable with a queued request and
after it drains. It checks database, registration and control counts
after each window closes. Set EVONWORK_TEST_SCREENSHOTS to an absolute
directory for all ten states.

In the isolated controller, Restart checks the reviewed profile, current
settings revision, installation metadata and local runtime identity
before requesting an idle stop. The same service lock covers shutdown
and replacement registration. The old login process records its runtime
ID after worker cleanup. Restart requires that confirmation and port
release before registering a new reader. It waits for the new runtime
to confirm readiness and has no foreground fallback. A confirmed clean
exit before readiness returns EVON-SRV-019 with a manual retry action
for the saved settings. Losing the control socket alone cannot establish
a clean exit. The retry uses the normal local ownership and selection
checks and never runs automatically. Changing the API
port or switching profiles requires a separate operation.

The isolated desktop controller also starts a reviewed Model setup
in the background when no foreground reader is running. The login
process must connect to the approving desktop over a private socket
before loading weights. It checks the stream and fresh tool receipt
before serving. Only the matching desktop can commit the ready record
and clear the pending review in one transaction. Failed or paused
checks leave the saved profile available for another attempt.
If the approving desktop disappears during file checks or reader
startup, the login process cancels the work and waits for cleanup
before releasing the port. The old approval cannot authorize another
launch. A new reviewed attempt can reclaim a confirmed inactive job.

In the isolated setup API a switch can bind the current background
runtime to a different prepared profile revision on the same port
and IQ1 installation. A pinned default blocks the switch. Before an
idle stop the controller checks the shards, authenticates the live
reader and rechecks both selections under the service lock. Only
after cleanup can a new trial start. If the authenticated trial reports
a failed stream or tool check, the controller waits for that exact
reader to exit and the port to be released. It tries the prior
profile once if permission, settings and both selections still match.
The switch remains failed even when the old profile comes back online.
Loss of the trial connection alone never authorizes a replacement.

If registration itself is refused and no job remains, Model setup can
offer Start previous profile. This manual action is tied to the failed
switch ID. Recheck the old runtime cleanup, saved profile, preferences,
installation and local owner under the registration lock. A competing
registration blocks recovery. The failure report for the attempted
switch remains available after the previous profile restarts.
The normal background switch control stays disabled pending additional
recovery and desktop checks.

The development service commands separate registration from readiness.
Start checks the reviewed local profile and installation, registers the
bundled CLI, then commits the enabled preference and selection digest.
The run action checks the registered PID and the selection again before
entering the foreground verification path. A changed selection needs a
fresh start. Stop removes the job while retaining the preference. Disable
also clears the preference. Status describes registration only.

For a running job, Stop and Disable first ask the matching login
process to pause admission. A single generation and queue span local
verification, worker warmup and serving. A private Unix socket binds the request
to the operating system user and PID, local port and runtime. The
service verifies the current owner file locally. It refuses to pause
with an active or queued ticket. While launchd unregisters the job,
new tickets receive the normal busy response. A lost controller or a
refused unload releases the pause. During startup, cancellation
interrupts shard verification between blocks and waits for an
already spawned reader to exit.

Setup failures produce a fixed diagnostic and exit cleanly to avoid
repeating a rejected launch. A lost serving worker retains crash
recovery. Status flags a registered job that exited cleanly and needs
attention. Stop and retry require the matching job definition and
two observations of the same inactive state when no PID is present.
An unavailable control channel still blocks removal of a live job.

Run cargo test --locked --bin evoninfer-client-host engine::background
from this directory to exercise the isolated control fixture. The fixture
uses a temporary home, a private control script and short test shards.
It exercises an authenticated loopback chat against a mock stream and
drops a separate test controller during a pause. Cancellation checks
hold verification and start a disposable sleeping child in place of
the reader. No test registers an account job or starts inference.

Failed foreground starts return a nonzero exit code and two fixed
lines on stderr. The first is a machine-readable EVON_GATEWAY_STARTUP
or EVON_LTS_STARTUP label. The second gives a recovery hint. No raw
error chain, request body, path or credential belongs in these lines.
The installer report reader recognizes the five worker phases health,
preset, manifest, exit and deadline. A rejected health response stops
the handshake before the preset request. The 240 second deadline and
the requirement to reap a failed worker still apply. Test readers use
two small temporary files and a shorter timeout for the stall case.
This does not switch the distribution launcher or select a new LTS.

## Opt-in local code grading

On macOS, pipe a generated solution into the installed
`local-engine/evoninfer grade transpose` command. The other supported
tasks are `wordy` and `bowling`. The command needs the packaged
Python extension. A missing extension fails this command only. The
console does not expose a remote code execution route.

Rust holds the expected outputs for 68 frozen cases. The build tests
compare them with the pinned Exercism suites under
`src/evoninfer/data/aider`. Only exercise inputs enter the temporary
directory with the solution. A generated probe invokes the solution
under the macOS sandbox with Python isolated and site loading disabled.
Rust compares each observation and emits JSON. Check the `passed`
field even on exit zero. Feedback contains up to four failed test
names. Missing observations, an invalid reply or a process failure
produce a nonzero exit. Treat a pass as evidence for these cases only.

The limits are 64 KiB of source, 16 KiB of observations, six seconds
of wall time and a three second CPU soft limit with a four second
hard limit. The monitor samples resident memory every 100 ms against
384 MiB. This sampling can miss short spikes. The child cannot use
the network or fork. The release check also verifies that a write to
an external marker fails. No interpreter fallback is provided.

## IQ1 memory budget

Both local launch paths check the 12 GiB engine limit before spawning a
worker and during warmup. The running host samples its own and the
child's physical footprint and resident size every 250 ms. It also
checks after the decoder queue, including setup probes. The charge is
the larger of combined resident size and combined footprint plus one
verified expert shard. The cold reservation stays out of the reported
sample peak. The peak is the highest observed charge and can miss
shorter spikes.

A missing process reading or critical pressure stops new requests.
Retry after the reading recovers. An overrun stops the owned child
and blocks requests until restart. The owner can inspect the retained
peak at /nano/diagnostics after the worker exits. Current usage then
has no reading. Restart the foreground process from its caller or a
managed worker from Server.

The idle timeout defaults to 900 seconds. Zero disables the timer.
The owner can also POST /evoninfer/unload. Queued calls, active
streams and profile transitions prevent release. The gateway keeps
the public endpoint, credentials and open installation handles, including
the shared library lock. Diagnostics show no worker PID or current charge
after release. Reading status or listing models leaves the worker stopped.

The next valid generation or live check revalidates the bundled executable,
private cache and pinned installation before launching a fresh reader.
Only a successful handshake and reader check allow the request through.
A rejected warmup returns 503. A later request can try again after
cleanup. Changed weight files require a new verified start. A budget
overrun or unexpected exit cannot trigger this automatic reload.

## Local checks

Use an existing developer bundle containing the reviewed local engine and
Harness. Run these commands at the repository root.

```sh
make rust-work-test EVONINFER_BOT_RUNTIME="$DEV_APP/Contents/Resources/harness/evonbot"
make rust-work-dev DEV_APP="$DEV_APP"
```

The last line gives the path to a new ad hoc app. Set RUST_APP to that path.
For the independent browser checks use Node 22.13 or later and a local
playwright-core installation with matching WebKit. PLAYWRIGHT_CORE may point
to its index.mjs if the package is outside the Node module search path.

```sh
make rust-work-webkit RUST_APP="$RUST_APP"
```

Each browser test uses the staged host with an empty PATH, a temporary home
and a private loopback endpoint. The Server case stalls HTTP, creates a
profile without downloading files, reopens the host and edits and deletes the
same record. The offline preflight case opens Self-check, runs a check,
restarts the host, reopens the report and runs a second check in Model setup.
It asserts that no model directory, transfer or ready record appears and
only status probes reach the fixture. Another Server case restores an interrupted download, checks its
progress and cancels it without removing the profile. The Work case types two
messages into the packaged editor,
checks the Standard system message and tool schemas, and inspects the second
request for the saved fact. The responses are fixtures. These tests measure
neither quality of generated answers nor model latency. See
[the startup diagnostic](RENDER-CHECK.md) for separate render and input checks.

## Return to local setup

After connecting to a different endpoint, use Model setup → Set up this Mac
to return to the saved loopback endpoint. This restores the local owner key
without requiring a running server, downloading weights or starting a worker.
The temporary connection stays out of saved settings. A connection check
that finishes after this switch cannot overwrite the restored endpoint.

The development WebKit case uses two separate loopback listeners and an
offline response on the saved endpoint. It checks the credential at each
listener and reopens the host with the same private home. The console case
also rejects address and key overrides and holds an older probe in flight
until the local selection completes.

## Engine update preference

The Engine switch persists the local download preference across launches.
The ordinary development host stores it without contacting GitHub. For a
distribution build, compile the Rust host with the packaged-updates feature
and place it at Contents/Resources/evoninfer-client-host. The desktop host
starts a background check after writing the launch URL. A successful check
is valid for 24 hours. Turning the switch off cancels a pending check and
prevents its output from being published while disabled.

Only the highest stable LTS above the pinned version is eligible. The
download stays in the private engine-downloads directory as a non-executable
archive. An invalid digest, ambiguous asset or incomplete listing fails
the check. The active worker, weight pins and executable never come from
this directory. Offline tests inject a loopback source inside the test
binary and inspect the staged bytes. Signed installer qualification still
needs to verify production packaging and distribution behavior.

## Changing the local owner key

In Server settings, choose Access and Change key. Use 16 to 256 visible
ASCII characters. The evk_ prefix is reserved for application keys.
The local console replaces the private api.key file and updates its own
live API listener without restarting the worker. Existing clients must
reconnect with the new key. Work retains its normal connection-change
check. Application keys retain their separate permissions.

With the engine stopped, the console reserves the saved IPv4 loopback
port during replacement. A different listener, another selected endpoint,
environment-managed credentials and conflicting engine operations block
the change. The console never sends the replacement to a remote server.
The browser test uses a private home and a new host process. A separate
managed listener test exercises both credentials and checks access rights
using a disposable worker fixture.

## Local startup diagnostics

A failed Start or Restart keeps its HTTP status and adds an incident ID,
time, reason and recovery action to the console. For an occupied API port,
use Review settings to choose a free port and save it before starting again.
Copy diagnostic copies only the displayed preview. On macOS the desktop
parent can request the fixed blank GitHub form with an empty object.
The app never attaches the incident or submits the issue.

The WebKit regression holds a disposable loopback port during Start and
checks the listener, preview and intercepted clipboard. It intercepts the
form request. Rust tests substitute the opener and reject other payloads
and non-desktop callers. This leaves the real system opener untested.

## IQ1 preparation

When the only missing prerequisite is a first download, Model setup shows
the remaining bytes and a Review profile shortcut. Choose Save profile to
keep the reviewed choices offline, or Save & download to queue the files.
Use Profiles to start the engine after verification. Saving alone does not
make the profile ready. Insufficient memory, unusable storage and pending
switch confirmation keep their warnings. The console reports the single
connection actually supported by the Rust downloader, separately from the
requested upper limit preserved in the profile.

The Rust host queues a transfer only after the user reviews the download.
Saving a profile alone requires no network. Profiles using the same pinned
package in the default library can share a queued or running transfer.
One worker reads 8 MiB ranges from the pinned Hub revision and uses relative
offsets on the 512 MiB mirror parts. A private staging directory keeps partial
files across interruption. Reopen Profiles and choose Resume after a lost
worker. Cancellation keeps reusable partial bytes. Both hashes and the marker
must pass before the directory is moved into place. Preparation never switches
engines or records a successful model startup.

The transport tests use local HTTP with small deterministic files. They cover
an interrupted download, an incorrect range, mirror offsets, a corrupt saved
prefix, refusal of additional unapproved bytes and an existing installation.
Real provider redirects, full-size transfer, custom storage, existing source
folder imports and configurable parallel connections still need qualification
or implementation. The development host uses a single download connection.

## First start from Profiles or Model setup

With the local server stopped, review the saved profile and confirm the
experimental configuration. Setup checks both installed files and the private
worker before admitting a request. Its isolated probe requires a complete
stream containing 42, one correct call for the first built-in agent ticket
and a follow-up with the fresh receipt. No external CI service is contacted.
The first visible digit and the worker's lifetime peak footprint belong to
this short check only. They do not measure a Work conversation.

Setup progress is available during verification. Pause stops the attempt
and retains the files and profile. File hashing can finish before the pause
takes effect. An edited profile, changed connection, invalid answer or
interrupted tool check cannot earn a new quick-start record. The profile
verification, last ready result and endpoint are committed together.
A reviewed start publishes its startup report in that same transaction.
Diagnostics link the report only to the worker that passed both checks.
On failure, the job keeps the reason and records the recovery outcome
when available. If history storage fails the job flags the missing report.
Cancelling a check leaves history alone. Quick start rechecks the
installation and worker without repeating the agent fixture or creating
a new startup report.

The process test substitutes a private reader with tiny mapped shards.
It checks a fragmented stream, wrong ticket, stale receipt, competing
edits, duplicate submission, cancellation during a stalled request,
successful verification, quick start, restart and child cleanup.

## Switching profiles

The Rust host supports a confirmed switch between prepared IQ1 profiles
in its default library on the same API port. The confirmation names the
running instance. Verification of the installed files happens while the
old worker is still online. Admission then closes to new requests for up
to five minutes while active and queued requests finish. Cancelling at this
point reopens admission without restarting the worker.

The host waits for the old child to exit before creating its replacement.
It keeps the original port reserved. If the candidate fails the stream or
tool check, or setup is cancelled after shutdown, the host attempts to
restore the previous launch settings with a new runtime identity. It will
not start another process if worker cleanup is uncertain. The setup result
distinguishes a recovered server from a completed switch.

The isolated reader test covers both cancellation stages, stale consent,
profile edits, restoration after a bad tool call, and a successful switch.
A per-home exclusive lock detects overlapping readers in the fixture.

## Checking a running engine

Self-check and Model setup can request a live check of the local IQ1
worker owned by this host. Review is bound to the running instance.
A switch invalidates prior approval. The check waits for one decoder
ticket, uses the startup streaming and tool fixtures in a private scope,
and leaves the live process and quick-start profile in place. Status
requests can still complete while the test stream is stalled.

## Offline preflight

Run preflight in Self-check to inspect the last prepared package with
the current launch limits, or the recommended profile on first use.
Model setup checks the choices visible in the editor. Both paths use
the pinned catalog and local file metadata. No download, hashing of
weight contents or model request is required. A matching file size
still requires integrity checks at startup. The report explicitly skips
streaming and tools and cannot mark the running service as verified.

The workspace keeps ten reports across preflight, startup and live checks,
including failures. Reports contain selected engine settings and check outcomes.
They exclude prompts, generated text, credentials and library paths.
Only a saved success on the same live service can mark diagnostics
as verified. A subsequent failed check clears that link. A cancelled
check adds no history entry.

## Local Chat JSON output

Request one JSON object with Chat Completions. The Rust service accepts
json_object or a named strict json_schema. An object schema must require
every declared property and forbid extra ones. The subset allows nested
objects, homogeneous arrays, strings with optional string enums, integers,
numbers, booleans and null. The limits are eight levels, 128 schema nodes
and 32 KiB for the encoded specification. Disable tools when requesting a
JSON answer.

The service rejects incompatible options before queueing. With or without
streaming it verifies one complete assistant answer against the requested
shape before returning any generated content. A refusal, duplicate key,
extra choice, tool call, invalid JSON or truncated answer fails this check.

For streaming JSON, headers can arrive before the result. The service
holds up to 8 MiB of reader data and checks the stop, usage, end marker
and complete body before emitting the answer. A failed stream sends a
sanitized error event without a successful finish. The final [DONE] marker
ends transport even on failure. Set stream_options.include_usage to true
to receive a separate usage frame on success. Ordinary text keeps its
incremental delivery. The tests use temporary loopback listeners.

## Playground Responses

The local service accepts stateless text and one function call per response
via POST /v1/responses. Direct and
streamed replies share the chat reader, credential scope, decoder ticket and
usage counters. Truncated plain text has an incomplete status. Missing reader
usage, a broken stream or an unexpected action cannot earn a completed result.
Replay messages for follow-ups. An automatic, non-strict function proposal
is held until the reader finishes. The caller can return a matching
function_call_output directly after the call, with the same call_id.
The adapter checks object arguments and declared names. The caller owns
schema validation and execution. No tool runs inside the adapter.
Stored, linked and background requests remain unsupported.

For JSON, send json_object or json_schema in text.format. Place name,
strict and schema directly inside the format alongside type. Omit tools
or set tool_choice to none when replaying a previous function result.
Both modes verify the object and token counts before returning a result.
The response repeats the requested format and includes usage. A stream
emits one verified text delta and response.completed on success. Malformed
or truncated output fails with HTTP 502 or a response.failed event after
stream headers. No partial JSON reaches the caller. The Responses text
limit remains 1 MiB.

The temporary reader regression withholds the last character until the
console has received the first. A separate WebKit fixture checks visible
text, the stop control and matching request labels while waiting. Set
EVONWORK_TEST_SCREENSHOTS to an empty private directory to save these views.
The Agent tool example checks the ticket before offering a manual result.
It checks status and receipt fields in JSON or looks for corresponding
words in plain text. This example does not verify arbitrary prose.

## Request recording

On the local Rust gateway, Server → Request traces starts with recording
off. The owner can toggle the default, inspect recorded calls and clear
history. Individual authenticated callers may override the default with
X-Evoninfer-Trace set to on or off. X-Nano-Trace is also accepted. Use
the returned X-Request-ID to inspect a call with the owner key.
The list shows the newest 100 calls. At most 500 records are retained.
Clearing history also excludes outstanding writes from the old history.

The gateway records route labels, HTTP status, error flag, timestamps,
wall and queue durations, and available usage and cached token counts.
It never copies the payload, credentials, private worker IDs or arbitrary
URLs into traces. Timing covers the gateway meter lifecycle after
authentication. A failed stream may have already sent HTTP 200.
The error flag records a detected interruption. These timings do not
measure screen delivery, first visible text or native decode speed.

## Release gaps

* Switching with actual weights, the confirmation dialog and live checks
  through the desktop UI still need end-to-end qualification.
* Strict functions and parallel calls remain unsupported.
  Real engine startup with full weights, SDK interoperability,
  diagnostics, evaluation and usage parity still need
  qualification. A loopback status timeout never qualifies a worker as ready.
* Production packaging, extension isolation and qualification on both Macs
  remain separate. Keep distribution disabled until the migration is complete.
