# Return checked JSON through the local Responses API

## Prior result

The [streaming Chat check](20270102T074818Z-streamed-chat-json.md)
left the stateless Responses endpoint to verify. On 46a20c1 the first
valid strict request returned HTTP 400 with zero calls to the reader.
That assertion stopped the baseline. No baseline count for later cases.

## First principles

Supported — A caller needs the requested fields and a reliable completion
signal before using a result. Check the object, stop, usage and reader
framing before publishing generated text. The first implementation
accepted five input and three output tokens reported as 100 total.
A second check now rejects that receipt in both delivery modes.

## Occam

Supported — Translate the flattened format once on ingress and restore
it on the public response. Share the existing schema and duplicate key
checks, token validation, admission and event writer. This avoids a
second parser or another reader invocation. Keep incremental plain text.
Forwarding the raw worker stream would expose an answer before validation.

## Pareto

Partial — Repair one reproducible blocker for callers using either JSON
format. No need to change the Work session, plugins or engine. Adoption,
frequency and the effect on a 16 GiB Mac are unknown. A packaging gap
now has higher priority than additional optional schema features.

## Decision rule

See ew-responses-plan. Use the stateless format in src/evoninfer/responses.py
and the constrained stop rule in src/evoninfer/engine/maxinfer.py at
46a20c1. Require correct format, exact content and usage, a completed
Responses envelope for valid answers, no leaked text or false success
for rejected ones and no invalid requests at the reader. Hold on any
regression. A truncated structured answer must fail closed even when a
different reference backend can represent it as incomplete.

## Results

Apple M2 Max, 96 GiB, development host. In the final isolated
structured_responses_verify_before_delivery test, one authenticated
loopback reader received 20 calls. Strict schema, generic object and a
strict follow-up after a function result passed in both modes. The last
case preserved the matching tool result and sent no active tools to the
reader. Each success preserved the exact Chinese text,
including whitespace, and reported eight tokens. Streams produced one
verified text delta and kept the same response ID through completion.

Wrong fields, refusal, truncation, unexpected tool, duplicate key,
missing usage and inconsistent total yielded seven HTTP 502 replies
and seven failed event streams after HTTP 200. No protected marker or
unverified answer escaped. The usage endpoint reported 20 requests,
14 errors and 65 input plus 39 output tokens, consistent with thirteen
accepted usage records including rejected answers. Five further
invalid requests returned 400 without incrementing the reader count.
The admission counter ended at zero.

On the final revision, make rust-work-test passed 42 unit tests and
nine console cases. The ignored Harness case passed on its separate
run. All-feature Clippy, the ad hoc development self-test and 11
WebKit cases passed. The two reviewed plain Responses screenshots
show Receiving and Complete for request one. The partial and final
text agree with the WebKit fixture and the final answer equals six
times seven. This covers plain text regression only. The 56 Python
structured cases passed on separate reference fixtures.

## Failures and limits

The first test build moved a value before inspecting it. Fixed the
fixture before running the baseline. The first 14-call implementation
passed its initial cases. The wrong-total counterexample then failed.
After sharing token checks, the 18-call fixture passed. Comparing with
the caller in src/evoninfer/static/playground-protocol.js exposed
a further gap. After replaying a tool result, Playground sends
tool_choice set to none while retaining the declaration. This returned
400 without a new worker call. Accept explicit disablement, validate
the declaration and strip it before forwarding. Repeated the suites on
the corrected host. Earlier attempts remain separate.

No changes to Work, tool definitions or the engine. The structured tests
exercise the local API through mock readers. A successful HTTP 200 alone
does not qualify a streamed result. Resource cost, user waiting time,
real weights, 16 GiB hardware, monetary cost, SDK parity with this Rust
host and distribution readiness remain unmeasured.

## Decision

Keep — Restore stateless JSON output in the development host. Roll back
if unverified content escapes, a disabled tool remains available or a
valid answer arrives in the wrong format. Keep the release on hold.

## Next test

The production build in scripts/build_desktop.py still stages a
PyInstaller host. Inspect the native launch path and test staging a
Rust-only core in a fresh local resource tree. Confirm the exact bytes
at the native entry path, empty-PATH self-test, offline launch and no
Python runtime in the core. Reject stale host resources or missing
assets. Keep extension packaging isolated and distribution disabled
until the remaining runtime gaps and release checks are addressed.

## Evidence

Source `156353439afd63d3547bb850d41a5ae204353b55`

Development host SHA-256 `f218eacd6d9eaedbe1c7482905adf872eddee4fc7ef56e453a70b2c102532089`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-responses-before | `10efd094954bb6912c59812d3f4524cde73e38677350444f6f4e1a8b13fd5a37` | No test totals |
| ew-responses-before2 | `f2849f0529c119bb1284058bcd6c359efbb3299c644d3bafecb7def99976d5e6` | 0 pass, 1 fail, 0 ignored, 0 measured, 41 filtered |
| ew-responses-clippy | `2612743d66c8b8f638900677b10238c523f9ffb243839e4ba7df3814893a3c4b` | No test totals |
| ew-responses-clippy2 | `f89d132bf13dea0a86854d3f898c5af1b5907168d6fb4ffffaa0ade91db67a3c` | No test totals |
| ew-responses-clippy3 | `104bd72091df0d75cf8981d3a13554d20f23b05a512cb98bf165975881627e2e` | No test totals |
| ew-responses-dev | `03c58c69a1225818742d741634019dec9a12dda65485bdfd7c41ebfd38ded986` | No test totals |
| ew-responses-dev.1 | `385531f3611f3807ba6059447cfecfc95e7793ea2e1887684d3f9cd3f8688a4c` | No test totals |
| ew-responses-first-host | `bf162c10c2271a5d4d6e7ce262de3edf57de197819a7c61b4e7de7b9f1ace52c` | No test totals |
| ew-responses-followup | `bc3d8a00d2b6d895fa563063487184085bda59989af939329cd469455ac1806f` | 0 pass, 1 fail, 0 ignored, 0 measured, 41 filtered |
| ew-responses-full | `ab23974120139c08040dabd2ec5b1949db478a4b43e5da46244b81ba7216cd41` | 42 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 9 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-responses-full.1 | `fd126ed449e4d527fec05885b204f07130822ecc12c74ab2c3d5cde75a8db003` | 42 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 9 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-responses-http | `f28dc0652931cfd7bf33e318e6ac8cbf6ad2c8f75dd22c6553337ae6ee5f82b9` | 1 pass, 0 fail, 0 ignored, 0 measured, 41 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-responses-http2 | `9072a562ae089642fb28d2a1525fbcfb26670f455aff637cd599c43ed2b37ac5` | 1 pass, 0 fail, 0 ignored, 0 measured, 41 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-responses-http3 | `fa17cec4c18f6eafb196aba6f1fd4d6fd8a11d25c9d437bf9299ddebee73ee6d` | 1 pass, 0 fail, 0 ignored, 0 measured, 41 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-responses-http4 | `fb4e4da032da94ee20404f53c33a3f53cee7be22b999e54b91a6b51827479b77` | 1 pass, 0 fail, 0 ignored, 0 measured, 41 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-responses-plan | `b8a35664dc80fd8345a0708f22d5dbde7e52d215d413c6c6ac7e8fc7718a71f9` | No test totals |
| ew-responses-reference | `26c3c2e139bc0edcf06f4c71faa80d052945a8d1a9e0d039a79d6e2c23431421` | No test totals |
| ew-responses-reference.1 | `5e8fb5224205d7f816d270b1b09e5ba0dded9f4be46070dc245ea39c1b8e1975` | No test totals |
| ew-responses-reference.xml | `b3994034dd728966bbfba3fb9a7e153e9dc7e7b4512a076fbbfa48a8eb5093fe` | No test totals |
| ew-responses-reference.xml.1 | `196d5ba21532ab2941d30159559a426e688873ed082b2373228ae8d101aebb50` | No test totals |
| ew-responses-screens | `7c1b1361e8816ce113caf7539a485290699544425a6a840c47fe2a527b6adfcd` | No test totals |
| ew-responses-screens1 | `e52df7debee6d2bf8142d38e70543f36f148de43ae1799a573057bdcb3523a95` | No test totals |
| ew-responses-usage | `1b622e06cd1ee9dd09f751828679d0622eda6d821d951f8df7ed172de8775462` | 0 pass, 1 fail, 0 ignored, 0 measured, 41 filtered |
| ew-responses-webkit | `6ab9f34a576f1e035640a9cf0b48b50c8df53828912eaeca87da358f4628cf1d` | 11/11 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-responses-webkit.1 | `22744cfae26a11d3cbdf12edbf13d95f92a0438dbf692493821262ebb56efeb3` | 11/11 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
