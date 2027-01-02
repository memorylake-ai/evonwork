# Explain a blocked local start and let the user copy the cause

## Prior result

The [Engine update follow-up](20270102T071109Z-engine-updates.md) asked
whether a failed Start reached the issue form. On f22f3a9 the console
returned HTTP 409 with the port conflict in the message. The generic
banner showed that message under “Couldn’t confirm startup” with no
diagnostic preview, copy control or manual report path. This failed
before the missing form route could be reached.

## First principles

Supported — The existing listener must stay alive. A second start must
fail and explain the next action. Holding the configured port with a
fixture reproduced the conflict without a model or a real user's profile.
The browser test checks the same listener after the host exits and
compares the copied text against the incident in the response.

## Occam

Supported — Reuse the console preview, fault strings, settings action
and published reason codes from src/evoninfer/startup.py at f22f3a9.
Keep the Start and Restart adapter separate from the menu and Stop.
Make the fixed form available only to the desktop parent session
with an empty object. Adding log upload or persistent incident storage
would introduce privacy and retention costs without helping identify
this conflict. Revisit if a reproducible ambiguity needs more evidence.

## Pareto

Partial — A missing diagnostic blocks the same recovery path across
startup failures. Fix that shared path first with no new dependency.
Only one cause has browser evidence. The number of affected users,
time saved and frequency on 16 GiB machines are unknown. Background
mode and tuning actions still need separate reachability checks.

## Decision rule

See ew-start-plan. With an occupied port and an empty private model
library, require one HTTP 409, the port reason, free-port instructions,
a review action and a copy matching the preview. Reject any path, key,
conversation marker or unexpected request. The only form action must
be a manual empty POST to the local console and the opener must accept
only the constant blank template. Revert on disclosure, changed failure
status or disturbance of the existing listener.

## Results

M2 Max 96 GiB, isolated WebKit, 1300 by 840, one Start per build.
The 64b98d3 development host failed the new diagnostic assertion once.
On the new development host the HTTP status remained 409 and the
preview became available in one of one attempts. Reviewed the two
startup-failure captures and startup-copy against the receipt. The
banner showed EVON-SRV-007, Review settings and instructions to
change and save the port. Copy exposed the development version,
reason, matching incident and UTC time. The diagnostic controls
were unobstructed. The transient notice partially covered a Settings
hint near the bottom in both failure captures. The screen still
showed Server offline.

The intercepted clipboard equaled the preview. Neither the preview nor
the response contained the temporary path, local address, private
markers or generated owner key. No form request occurred before the
manual click. That click made one intercepted empty POST. The listener
remained bound and the fixture received no unexpected requests.
ew-start-screens records local image hashes.

make rust-work-test passed 37 unit and 9 console cases, then the one
separately selected bundled Harness case. make rust-work-dev produced
the ad hoc host. make rust-work-webkit passed all 11 cases including
the occupied port. The shared make ui-lint suite passed 127 cases
with zero skips and completed its native toolbar check. The shared
suite exercises the existing console fixtures separately from Rust.

## Failures and limits

The initial async callback failed compilation. A concrete future with
a Send bound passed both focused tests. Clippy rejected lazy error
construction. An explicit timeout result check passed the second
all-feature lint. No failed baseline was replaced. The restart reason
mapping and opener are isolated tests. The browser used a simulated
native bridge. No real clipboard, system browser, GitHub issue or
model was involved. The test stops at recovery controls and does not
prove a subsequent successful model start. A signed build, 16 GiB
results, elapsed user wait, memory, storage and monetary cost are
unmeasured during the migration.

## Decision

Keep — Restore this local failure path and retain the release hold.
The production build still packages the Python host. No previous
installer or earlier machine results qualify the Rust replacement.

## Next test

Test the local Chat Completions structured output contract against
tests/test_structured.py with a loopback worker. Capture the existing
rejection first. Start with a strict bounded object and independent
verification of the actual answer. Accept a valid object and reject
a missing field, duplicate key, refusal or truncated reply without
a success receipt. If the contract cannot be verified on a path,
keep that path disabled and record the gap. Leave live inference
and public performance claims out of this check.

## Evidence

Source `71469921409439f4c683e69d60629151392b9ee9`

Development host SHA-256 `6221191a0530dd90e98d54a71ebc8bb7d7e52bd2b6e5d9ec90ea7445e85ea6e5`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-start-before | `c6fa9e2363159e543a4955549eb7130c9f14acb89ecf425b4d7d2f6059ebbf6e` | 0/1 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-start-clippy | `ae35056a218d4c08768690de8a19681ebcdc574a6794ce9ac148258e14dca40f` | No test totals |
| ew-start-clippy2 | `909adbe9492c0fc97440337e222624dcfb46ee9a7d7068f93867b7e58baa2b47` | No test totals |
| ew-start-dev | `7a340343e79210d575d40c35ecb3b5b0f3164aa0a21953e592ea22fea24aeae1` | No test totals |
| ew-start-full | `0f8df7a72f1a0ac73eaff70696095b05d924077ad8a7a93c654d6f0d9098d635` | 37 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 9 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-start-plan | `6263e591f90da32d5284d485380893f50899c9c93491cb17a16c35566ad742a5` | No test totals |
| ew-start-screens | `71241159953dc70b74da5a66cdffa24e0801ca50cfe270f3912bead92ac5de3b` | No test totals |
| ew-start-ui | `c779e27c0a8f504d2ce2ef75190553026977fed7a47b9d91232e11e23150ac60` | No test totals |
| ew-start-ui-passed.json | `1ef2fe06623a821110a5042d7e8fef586f3b89fa2a52a17fca2f0611aaf1dffb` | No test totals |
| ew-start-ui-tests.xml | `39f4df9ff387295da9bcfc3078b8df6ce142f70742ed54cdca2c6b17bf951927` | No test totals |
| ew-start-unit | `cf058be89a104b823292951511ba007183e15b06bb83a2a4e7fff2f4db2cfc9f` | No test totals |
| ew-start-unit2 | `bce45a80894418c38798beaec2ed32cf2e307d82725981a0e875cce6ec8720fd` | 2 pass, 0 fail, 0 ignored, 0 measured, 35 filtered / 0 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-start-webkit | `2580d9599c1ad90093b5f23ecf4d0ddd67c56461abe19e87899ce00320dd5723` | 11/11 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
