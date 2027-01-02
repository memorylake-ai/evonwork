# Return text to Playground and keep both progress indicators in sync

## Prior result

The [baseline decision](20270102T053519Z-external-baselines.md) selected a
stateless text request and early streaming against a local reader. The new
console test reproduced the predicted HTTP 404 before the adapter was added.
The experiment used the same Open Responses basic and streaming cases as
design references. It did not run the external conformance suite.

## First principles

Supported — A user should see the first available text and know whether
the answer is finished. Two independent fixtures withheld the last part.
The console received a delta before the mock reader resumed. WebKit showed
a partial answer and an active stop control. Inspecting the baseline image
also revealed a contradiction missed by the first passing browser test.

## Occam

Supported — Route both protocols through the existing authenticated reader,
queue and accounting. A proxy or a second worker adds lifetime and memory
cost. Waiting for the complete text would hide progress. The adapter keeps
a bounded partial line and text buffer, and reuses the same output item for
terminal events. One label update on receipt of headers preserves the
inspector control. The scope remains text only.

## Pareto

Partial — Compose defaults to streaming. Removing a guaranteed failure on
a selectable path takes priority over refining diagnostic reports. The
status fix applies to both Playground endpoints. Frequency of use and
benefit on a physical 16 GiB Mac remain unknown.

## Decision rule

At 37541cc require one reader request per accepted text input, no extra
reader requests for unsupported input, accurate usage and early delivery.
Reject false success on missing terminal data, unexpected tool calls or
reader failure. A dropped body must release admission. After the baseline
screenshot, add a visible consistency check for both labels during and
after streaming.

## Results

Apple M2 Max, 96 GiB. The Rust 0.12.0 development console returned HTTP
200 on one plain and one streaming request in isolated temporary storage.
The first returned 42. The second delivered 你 before the reader was
released, then 好, matching the final 你好. Two reader calls accounted for
14 input and 4 output tokens from synthetic usage records. Six invalid
requests returned 400, one wrong credential returned 401 and paused
admission returned 503. The reader count stayed at two.

A separate byte-fragmented test produced one incomplete result at the
output limit and five failures for a missing sentinel, missing finish,
reader error, unexpected tool action and missing usage. None emitted
a completed event or exposed private reasoning. Dropping a stalled body
reduced active tickets from one to zero.

WebKit used a separate synthetic HTTP fixture with one request in each
run. At 1300 by 840, the previous development host showed 四十 with
Receiving in the conversation and Sending in the inspector. The new host
showed Receiving in both places and Stop receiving. The final capture
showed 四十二, two Complete labels, Send request and the fixture counts
of 7 input and 2 output tokens. The text matches 6 times 7 by arithmetic.
This verifies display of a known input. It provides no model quality score.
The four screenshot hashes are in the local screen manifest.

The final Rust checks ran 28 unit cases, 6 ordinary console cases and
the one packaged Harness case in its dedicated pass. Five development
WebKit cases passed. The ordinary console pass excluded the packaged
case and the dedicated pass filtered the other six.

## Failures and limits

The red test observed one 404. The first targeted run after translation
passed, followed by a two-case pass with interruption and admission checks.
The first browser command treated the app argument as another test file.
Both runner errors occurred before any browser case executed. The corrected
command ran one case against the earlier host from d4ea44a. Its assertions
passed despite the stale Sending label. Both captures were retained and
the final run checked the labels explicitly. No retries were pooled.

The WebKit fixture validates the interface separately from the private
reader test. Real engine compatibility, real generated content, 16 GiB
resource use, latency, install size changes, tools and structured output
remain unmeasured or unsupported. No model, signed installer or release
qualification was started.

The first shared UI gate rejected 125 passes and two skips. The overridden
Harness path was relative. Both Work memory browser cases required an
absolute executable path. The full recheck using the verified absolute
path passed all 127 with zero skips or failures, including those two cases.
The JUnit totals and UI receipt match the tested source. Keep both runs.

## Decision

Keep — Retain the stateless text path and aligned labels. Reject unsupported
semantics before decoding. Reopen the decision on a mismatched final item,
usage or false completion. Do not claim full Responses compatibility.

## Next test

Can Playground return an independently verified tool result over Responses?
Use a private reader with the existing read_ci_run example. Verify the
requested Q-104 argument, a unique call ID and the exact fixture result
through the next reader input. Check the final rendered answer against the
receipt and capture it. Inject a wrong ticket, a truncated argument and an
unmatched call ID. No invalid case may receive a successful tool result.
Keep unsupported actions unavailable if validation fails.

## Evidence

Source `a9829bba4a4e4f8b0d4a1a414ee8939aaa880b32`

Development host SHA-256 `1d330077f04cdf671b8e8f76a9ee4053377a6265f08070c0ea672dbd277e77f3`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-responses-all | `74b68d81cca4911c6dd135a303f81663acad4b7ee500dc6ba393be1a2143c5e5` | 28 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 6 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 6 filtered |
| ew-responses-baseline | `2047b5a65e48f3b35cada22856cd8b5ae6c9ce483a3468676d48b44c19523354` | 0 pass, 1 fail, 0 ignored, 0 measured, 26 filtered |
| ew-responses-clippy | `efe54c507f5fb1e06ee666d388e821d2a013934a786310020833852951a95eda` | No test totals |
| ew-responses-dev | `e449016af0671a4f84001741f01cccbcbc6e6c30c04acb97a912368c569e2b5e` | No test totals |
| ew-responses-first | `cd7fa98b4405705bc687d3dee6f7c7c8bc702271aec5c08e0b91b397080f8877` | 1 pass, 0 fail, 0 ignored, 0 measured, 26 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-responses-plan | `60163511490ebb5362fd088cd33414adb1836192042e62326ecb7d4b7689b874` | No test totals |
| ew-responses-screens | `2ecfc53a2d1dbf64f7af41b6919384d7f0b9a26de48c12fd9e263ead616a9a78` | No test totals |
| ew-responses-streams | `9b714ed038908897b4e9b79812706b097456c502ea92d3734cc51ef80ba1c254` | 2 pass, 0 fail, 0 ignored, 0 measured, 26 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-responses-ui | `9fe5c88fde42e6017f4d6e8555a13a9bbd38f90407a3af40dd19ac900d86dea2` | No test totals |
| ew-responses-ui-baseline | `89d7d599e1d7daba3c904accc0b00b70b723725b6b7b9ad9298e6e12b14c46f3` | 0/2 pass, 2 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-responses-ui-passed.json | `02b3fef2ec3d186e11fbc668e77abd5c7a0155e4b88311b605f979a1f1a6cc79` | No test totals |
| ew-responses-ui-recheck | `4b222dae9528a95362bd98aada30eaf105854144198a329e462e99856e9037f1` | No test totals |
| ew-responses-ui-skips.xml | `8d14d238a12406c7e8413195ed52dbef94ca26e749de294d1a4084585bc85f51` | No test totals |
| ew-responses-ui-smoke | `eba31a13400a6fd14c24631feef53510a4d929e9e5e14ef4df646795d5bc1c54` | 1/1 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-responses-ui-tests.xml | `4d238b620984182602eb9589fb55cc82fb52f4ad4883b5653190700a48dfb506` | No test totals |
| ew-responses-webkit | `1d22774f33ca4c690a2014798e3c04961f1ee09128ba5d8308ef8d4493df9253` | 5/5 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
