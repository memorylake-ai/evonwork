# Deliver verified JSON to streaming Chat clients

## Prior result

The [non-streaming contract](20270102T073456Z-chat-json.md) left
streaming blocked. On 491ac99 the first valid strict request with
streaming enabled returned HTTP 400. The private worker saw zero calls.
The baseline test stopped at the status assertion.

## First principles

Supported — A valid-looking prefix can still precede a refusal or
truncation. Hold the generated data until the final reader envelope,
usage, end marker and object all check out. A paused mock reader sent
the entire object before the finish decision. The caller received no
body chunk while the test held the reader. The same prefix produced
either the requested object or a sanitized error after release.

## Occam

Supported — Reuse the service ticket, existing 8 MiB body limit,
duplicate-key decoder, text checks and strict verifier. Rebuild only
the verified Chat events. No extra worker, background job or dependency.
This delays structured content until the reader finishes. Streaming
unverified fields sooner would make them impossible to retract.
Revisit buffering only with evidence of a size or resource problem.

## Pareto

Partial — A shared path supports both object and schema clients that
request streaming. Keeping ordinary text delivery separate avoids
adding this wait to normal chat. Frequency in office clients, costs
and the experience on a 16 GiB machine remain unmeasured.

## Decision rule

See ew-stream-plan. Follow the local reader cases in tests/test_structured.py,
the LTS truncation rule in src/evoninfer/engine/maxinfer.py and the
stream error contract in src/evoninfer/api.py at 491ac99. Require
exact verified content, one stop, requested usage and released
admission. Fail on early content, leaked counterexamples, false
success or a stuck permit. An HTTP 200 or [DONE] alone earns no credit.

## Results

M2 Max 96 GiB with temporary state and two authenticated loopback
listeners. The first new run exercised 10 requests. The expanded run
made 16 worker calls for 16 requests. Of 15 completed transports, two
returned the original Unicode object with the same whitespace and one
stop each. The strict case returned a fifth frame including the
transport terminator, with eight total tokens and two cached. The
generic object used four frames with no usage requested.

The remaining 13 completed transports each carried an error and
terminator, no fixture marker and no finish reason. Cases included
refusal, length, two choices, a late delta, trailing invalid JSON,
an interrupted reader, data after the sentinel, a tool call, a changed
ID, a boolean index, missing sentinel, missing usage and impossible
cache counts. Admission returned to zero on each. The sixteenth
caller disconnected before the reader finished. The ticket released
while that reader was still blocked.

Before cancellation the usage endpoint counted 15 requests and 13
errors. Five accepted usage frames of five input and three output
tokens matched the recorded 25 input and 15 output tokens. These
include metered work later rejected for invalid completion. There is
no token estimate for streams without an accepted usage frame.

make rust-work-test passed 41 unit cases, nine console cases and the
separately selected packaged Harness case. All-feature Clippy passed.
make rust-work-dev and make rust-work-webkit passed the ad hoc host
self-check and 11 browser regressions. The 56 existing Python structured
tests passed on their separate reference fixtures. These do not prove
Rust SDK compatibility.

## Failures and limits

The initial unmodified host failed as predicted. The first implementation
passed the initial fixture. Repeated with six additional counterexamples
and checked usage after moving metering behind frame validation.
No interface changes or external actions. An 8 MiB transport bound
limits input bytes, not total process memory. Real engine framing,
signed artifacts, 16 GiB resource costs, monetary cost and user wait
remain unmeasured during migration.

## Decision

Keep — Enable checked Chat JSON streams in the development host only.
Retain the release hold. Roll this path back if malformed content
escapes or a disconnected client keeps the listener occupied.

## Next test

Exercise a strict object through the local Responses API with the same
loopback worker. Verify the current rejection and preserve the requested
text format and usage in a valid response. Reject wrong fields, refusals,
tool calls and invalid schemas without completed events or disclosure.
Check the underlying worker request, not just the envelope. Keep
unsupported modes disabled until independently checked.

## Evidence

Source `a5f4b185097c975ed699245cd7c27665538ea460`

Development host SHA-256 `f739c4000b1f6c66531080fd131b16725737219b46a3960a616516fcf8d892b0`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-stream-before | `6badad82965613665f959d1a609ccfc0316d7046523e9959b72937be6986b7f0` | 0 pass, 1 fail, 0 ignored, 0 measured, 40 filtered |
| ew-stream-clippy | `549ff58191feea8cb3085a2916e879ad81e21aa222a397d6c507727f9f3050d5` | No test totals |
| ew-stream-clippy2 | `00f7c336ee010670065005d5e4f0140ce5d0703bcffe36f5f7ea17eff5b28dc9` | No test totals |
| ew-stream-dev | `e8a139ba7ca618caeff3a560b2c3bbef6be5371285a2fa39d35c949573fba72c` | No test totals |
| ew-stream-full | `1feba4ea9e84f942c68473ca5f451255dfac23107e3a622955dbb9528ed452e4` | 41 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 9 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-stream-http | `611d0ed58e32b4a395ff17cbeee0a9db996fc27dd902c4cf2cf1f26d6201a74c` | 1 pass, 0 fail, 0 ignored, 0 measured, 40 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-stream-http2 | `e9ae9dd83ccf200192465efc63540ac929c11ef32a1fa3784296f16c75ed8b77` | 1 pass, 0 fail, 0 ignored, 0 measured, 40 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-stream-plan | `61cc5584e433c7d3117ba126632bbfb17ff449bf447d4fb7c5315c6bc534e22b` | No test totals |
| ew-stream-reference | `0f07acd4be028aa6c9308b722efed4e5b0857d30d6843b719b0ead4ab4bd2ad8` | No test totals |
| ew-stream-reference.xml | `867b5ed286c1c863c476ca550f6e59b542fbbdb7ad9709145a9da5cee1eae41e` | No test totals |
| ew-stream-screens | `e34bc9090d784dcf282e37410fa8833efc89db563d15077da84057d924576dc2` | No test totals |
| ew-stream-webkit | `cdd0889444e293581f9446d947fffd8d33f2cf0ffcb7ab0594f438e97ce61b91` | 11/11 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
