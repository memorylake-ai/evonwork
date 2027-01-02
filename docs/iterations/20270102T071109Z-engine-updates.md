# Remember the Engine download switch and keep updates separate from activation

## Prior result

The [owner key follow-up](20270102T065349Z-owner-rotation.md) asked
whether the Engine switch worked. With 6732020 and the ab95f30 development
host, a single WebKit click produced one POST and HTTP 404. The screen
showed Unknown console endpoint. The switch returned to on and there
was no stored value. This confirmed a missing opt-out path.

## First principles

Supported — An offline user needs a durable choice, even when discovery
cannot reach a server. Check the SQLite value and reopen the host after
each change. A separate loopback test observes requests, inspects file
bytes and permissions and rejects a late publication after cancellation.
The pinned engine version stays visible throughout.

## Occam

Supported — Reuse the existing switch, boolean setting, reviewed tag,
HTTP size bound and private storage helpers. One background task per
host handles pagination and streaming. No extra service or client
credential is needed. A settings-only patch would silently ignore
opt-out during staging. Directly installing discovered assets would
bypass review. The development host explicitly distinguishes preference
storage from distribution downloads.

## Pareto

Partial — This confirmed 404 affected every attempt in the one offline
baseline. Restoring control over background traffic matters before a
production packaging change. Real usage frequency, network savings and
user impact on 16 GiB hardware remain unknown.

## Decision rule

See ew-lts-plan. Preserve the local contract in src/evoninfer/engine/lts.py
and docs/evonmaxinfer.md at 6732020. Require one successful write per
click and the same value across launches. Reject malformed preferences
and changes from a different endpoint. Require no request while disabled,
a single check per successful 24 hour window, strict numeric selection
across pages and matching SHA-256 before publication. Reject a fallback,
an executable download, an active engine change or staging after opt-out.
Stop at inert storage. Never execute the fixture or change installed pins.

## Results

M2 Max 96 GiB, Rust 0.12.0 development bundle, WebKit at 1300 by 840,
temporary homes and empty PATH. Both final clicks returned 200 with
one POST each. The stored values were false then true. A new process
retained each choice. The four inspected screenshots in ew-lts-screens
show the original error, off, on and reopened states. The browser case
created neither an engine download directory nor a model directory.
Five invalid payloads returned 400. A remote selection returned 403.
The engine profile and revision remained unchanged.

The independent loopback service supplied 100 rows then a second page.
Selection of synthetic v2.10.0-lts over v2.9.0-lts required two list
requests and one archive request. A duplicate launch and an immediate
repeat added zero. Expiring the timestamp added two list requests with
a valid cache. Damaging the cache and expiring it again added three.
The one file matched the fixture byte for byte with mode 0600. Disabled
and nonlocal startup produced zero requests. Opt-out closed a pending
request and a separately queued result produced no archive while off.

Missing and duplicate assets, a duplicate winning tag, malformed digest
and corrupt bytes all failed without a lower release being downloaded.
A list with no newer stable tag cleared a stale candidate. The final
Rust run passed formatting, Clippy, 35 unit tests and nine ordinary
console tests. The one omitted packaged Harness test passed separately.
All ten development WebKit cases passed with zero skips. The separate
shared UI gate passed native checks and 127 browser cases. The XML
contains all 127 with zero failures, errors or skips. Its source stamp
matches 64b98d3.

## Failures and limits

The first three fixture tests failed when SQLite refused the macOS
temporary directory symlink. Canonicalizing the test root kept the
no-follow guard intact. The focused reruns and final full suite passed.
These checks used local data and disposable listeners. No live GitHub
discovery or archive, real model, 16 GiB Mac or signed distribution
was tested. Network cost, memory use and real startup impact are
unmeasured. The production packaging migration must build the host with
the packaged-updates feature and verify the final desktop path.

## Decision

Keep — Restore the setting and bounded background staging. The default
development host cannot fetch updates. The staged archive conveys no
execution trust. Keep the current pin and release hold until the Rust
runtime and signed two-machine acceptance are complete.

## Next test

Reproduce a failed startup or restart from the local console with a
disposable profile and no real model. The native report-issue action
requires a structured diagnostic. Check that the earlier failure
actually reaches the preview before adding a handler. Require a useful
reason, a recovery action and no path, secret or conversation data in
the displayed and copied report. Intercept the form opener locally.
If the action is unreachable, repair the first user-visible failure
before the outbound step. Never open or submit a real issue in this test.

## Evidence

Source `64b98d359ee1ba879cdfb83138ad51ed89b07ab4`

Development host SHA-256 `c03b007cd7b10bd9e59f28279ee2a9a5152fdf3de9b22faee5eb03ab505f7ea0`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-lts-before | `8f58bbcd4701196e6592f8d39d1e4d25035fb1108bcf073da6ca94dc37917c4e` | 0/1 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-lts-build | `c639aec1b59eba72b5b718a1c74b8c21de1cf8dd248768644455588785e8ea04` | No test totals |
| ew-lts-clippy | `4b2b639cac19cad8be0c95ab5a48a163981c987bf2417120d2fe819840c4580f` | No test totals |
| ew-lts-clippy2 | `f8bcb1780b8aedf7a462c59593a072d8f5d72e1557f0d9713df02453883572ac` | No test totals |
| ew-lts-dev | `b46741647e6c035d26ffabeb5f654bff31053eafb0a60d20d12925ad474e177d` | No test totals |
| ew-lts-full | `f43612e702aa01a7a4f42ccb6c963c42b0c745a4e66c6390e901a705a1c7187a` | 35 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 9 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-lts-guard | `fc1306213947b9e8ec3252d51e31d6d57e4589414c23dc8e8a5c3e2999b2a743` | 0 pass, 3 fail, 0 ignored, 0 measured, 31 filtered |
| ew-lts-guard2 | `21d403a336e9b88f664ed0ae65a12b7b15f12993170b769bf4f9572cf327015d` | 3 pass, 0 fail, 0 ignored, 0 measured, 31 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-lts-guard3 | `8e9bd012cccf861d8e9919c054fefcea46ea99a6cec8837ebade25ae9d83a1c6` | 3 pass, 0 fail, 0 ignored, 0 measured, 31 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-lts-plan | `f1ae38f4a560e4bc820e6c00fe8a3b490a5c175c7f0122443877e6a2b2dd33e6` | No test totals |
| ew-lts-screens | `9c23e1d64eea3275c949da302862dd6dc59f3d4fc2072123f7e811c0d8ac280d` | No test totals |
| ew-lts-ui | `1ac40d4190f8c07f6e2b9a2cb9c2366adf38b7bae02143bc3f727639d16d7762` | No test totals |
| ew-lts-ui-passed.json | `20ce02a16054e9ccaa04b38f8799b9f27993aba9d9e4ee5f0e5aae2ba1708dac` | No test totals |
| ew-lts-ui-tests.xml | `890e1a5de82451ca0ae77880d6e733c9b7fa079943cf48a2be6ee765ae427959` | No test totals |
| ew-lts-webkit | `5bd82666462bf3a1618be7cbed833973e9c691d38ccebc7077ff2934e5b49082` | 10/10 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
