# Release checklist

Complete this checklist for the exact revision and hardware named in the technical report. Use the [issue board](STATUS.md) for current state and ownership.

- [ ] Resolve all P0 issues. Review every open P1 with the release owner.
- [x] Reproduce the clean-checkout setup, fixture self-test, lint, API contracts and browser workflow.
- [x] Build and test native Rust, Zig, Lean and Metal on a supported Apple silicon Mac; record every failure against clean upstream.
- [x] Verify real OpenAI SDK calls, Pi tool execution, cold/warm long-prefix parity and each advertised benchmark.
- [x] Match input hashes and passing case identities before advertising a throughput improvement.
- [x] Generate the desktop app, verify its signature, open its native window, verify its sidecar and verify the mounted image.
- [x] Check original Apache-2.0 terms, upstream notices, model download terms and source archive contents.
- [x] Render and review the technical report, product report, documented limitations and public guides on the reference Mac.
- [x] Publish the source repository and enable [private security reporting](../SECURITY.md#reporting).
- [ ] Verify the signed source and its release evidence on the local CI matrix.
- [ ] Developer ID sign, notarize, staple and validate on a clean second Mac before public distribution.
- [ ] Publish the tagged source and signed artifacts only after maintainer authorization.

## End-to-end experience

- [ ] Compare first use, reopen and complete task times with the matched
  control. Include queue time, retries, failures and any preparation moved to
  installation or the background. Record memory pressure, swap and cache size
  alongside the results. Identify the slowest stage on each Mac.
- [ ] Check immediate progress, one action per submission, cancellation,
  recovery and stale results after switching a model, folder or session.
  Keep required permissions in front of each protected action.
- [ ] Provision ordinary Office dependencies at build time. With an empty
  home and no network, check all three formats. Review setup calls in each
  Office task. Standard operations must not install packages at runtime.

## Before signing

Run `make -j1 client-acceptance` before building the distribution image. It resumes
each missing phase on the same revision. To force a fresh run, invoke the
individual phase targets. Check the new revision again after any fix. Run the signed gallery when Work requests have
drained. A restart must return a successful response and a new runtime ID.
Never discard an active request to take a screenshot.

## Full acceptance for the EvonMaxInfer transition

On each new stable LTS, start a fresh evidence directory. Record the exact client
commit, engine tag and commit, upstream and bundled binary digests, weight
manifest and shard digests, physical hardware, time and command for each run.
Add the signed, notarized and stapled DMG SHA-256 to every installer check.
Keep failures and partial runs. A new installer needs its own full qualification.

1. Inventory the tests, datasets, release workflows, Server routes, Work views
   and native actions on the candidate. Map each feature to a test and observable
   outcome. Add missing regression tests before signing. Run the portable
   contracts on Python 3.11 and 3.12, Rust host tests with the packaged resources,
   native LTS contracts, self-test, lint, release verification and performance
   journal checks. Use the trusted approval path for all external code.
2. Install Chromium and WebKit with `uv run --locked playwright install chromium webkit`
   on the clean signing checkout. The following two phases can run in either order.
   Keep the project Python on PATH and use one phase at a time on the test Mac.
   - Run `make -j1 client-headless` even while locked. It checks formatting, UI
     inventory, contracts and Chromium. Continue local quality, physical baseline
     and other independent jobs regardless of desktop availability.
   - Run `make -j1 client-desktop` with the test user's session active. This covers
     the native toolbar, menu, update highlights and Mac WebKit. Mark fixed WebKit
     cases with `pytest.mark.desktop`. Parameterized WebKit cases using `engine`
     or `renderer` are assigned automatically. Locking defers this phase only.
   - Run `make -j1 client-acceptance` to resume missing work and merge both reports.
     A pending phase returns nonzero. The gate checks commit, per-phase XML hashes,
     matching inventories and exact case identities. Skips, external filters,
     duplicates and missing tests block signing. Archive `.build/client-*.xml`,
     `.build/client-*.json` and `.build/ui-passed.json` per attempt. A standalone
     `make ui-lint` is a narrower development check.
3. Run the signed client in disposable homes. Exercise first launch, recommended
   IQ1 on 16 GiB, existing weight reuse, interrupted transfers, checksum failure,
   resume after relaunch, and a second profile downloading during active work.
   Verify notification, cancellation and confirmed switching, a single active
   runtime and retained weights after profile deletion. Verify offline use
   after provisioning and recovery after a failed start or restart.
4. Use the installed Work UI with real model output. Check a first chat without
   folder setup, scoped file access, tool receipts, structured output, long
   conversations, compaction, memory recall, editing, deletion and isolation.
   Exercise plugins, automation, permission denial and revocation. Write local
   HTML, open it with the browser tool, capture the result, change the file
   and verify the updated rendering and image previews in chat and the sidebar.
   Use disposable local fixtures for all writes and external interactions.

   From 0.12.0 Build 33, preserve the host launch to login ticket interval
   separately from navigation to the start acknowledgement, Work frame and
   editable composer in both signed profiles. Keep the durations in seconds in
   each profile's `work_entry` and `work_reopen` records in `capture.json`.
   Never save login URLs.
   With the model already running, require `host_to_input_s` below 0.500 s
   in both profiles. Start the clock before spawning the sealed host, after
   preparing the browser. Click, type a unique value, read it back, verify
   Send is enabled and clear the draft. In each profile, measure
   `host_to_workspace_s` from the same start. Allow at most 3.000 s on
   the first launch in a fresh home. Close the page and host, then start
   another host and page with the same home and ready model. Require the
   reopen to take strictly less than 2.000 s. Check both input timings
   independently. Keep 1.000 s as a future optimization goal. Check the authenticated
   conversation editor, workspace, access and model selectors and visible
   Send button. Preserve failures even when initial typing meets the target.
   Separately, require `native_work_entry.fresh_s` and `reopen_s` each below
   1.000 s from spawning the actual signed Mac application to writing and
   reading back a marker via Accessibility in its own New message field.
   Never submit this marker. Use a disposable profile, the same ready local
   server, and an unlocked desktop. A missing, locked or unverified result
   blocks release. Preserve overruns at full precision. The first open of
   a profile excludes installation, Gatekeeper assessment and model startup.
   Start an independent timer on Enter for every signed Standard read,
   early queued read and small-window greeting and read. Require first
   visible answer text or an independently verified visible file action in
   under 2.000 s per turn. Include the entire wait for a queued message.
   Ignore thoughts, status text and tool names in prose. Retain unrounded
   first-output and completion times separately. Keep existing reports
   under the rules used when collected.

   From 0.12, keep the Chromium and WebKit click-to-POST and click-to-visible-
   receipt samples in JUnit. The signed Work plugin must select 5D then 1M,
   reject the stale reference between them, block a denied origin without a
   request and render two different local screenshots after a layout repair.
   Preserve the sequence, lookup, click-through-snapshot, read and screenshot
   timings in milliseconds under `.build/ui-signed/<tag>/<attempt>/` and in
   `capture.json`. Report correct targets over attempts, wrong targets and
   repeats from the observed sequence. In both Work presets, match the new
   browser click ID to the receipt, one valid POST and the final answer.
   Record tool and request counts, time to the prompt, approval click to POST,
   POST to answer and total turn time. These are individual local fixture
   observations. Keep them separate from model throughput and live web latency.

   For Build 33 and later, verify that a delayed local button update
   occurs exactly once and a persistently busy preview returns no actionable
   references. Keep both durations in the click report. Run the
   [14 Office tasks](../examples/work-business/README.md) on the installed
   image. Archive the manifest, turns, delivery grades and efficiency report
   locally. Keep task failures and timing gaps visible. Check all 14 cases
   for complete timings, tool results, permissions, content and delivery.
   Review the generated files separately in Word, Excel and PowerPoint.

5. Walk every Server page and Work view in the signed gallery. Check SDK and
   streaming requests, schema errors, cancellation, authentication, per-key
   usage, diagnostics, cache, restart and evaluation datasets. Compare visible
   status to API results and actual file or process changes. Exercise native
   full screen and the signed updater lifecycle on disposable app copies.
6. Use the same image for the physical Mac pair. Verify post-readiness Work
   TTFT, independent zero-hit Agent and Code actions, exact 1K continuations,
   200 first calls and 30 negative controls per host. Follow the timing and
   memory limits below. Keep independent checks running after a failed case.
   Report every outcome and evidence location. Any missing or failing required
   path blocks promotion. Recheck the final website, feed, release and public
   download against the verified image.

## Hybrid release verification

GitHub runs Quality and Website release evidence on Linux for pull requests,
pushes to main and version tags. Only ordinary pushes to main by the release
owner use `owner-main`. Other runs wait for the owner in `owner-approval`.
Review the exact revision and workflow changes before approving a run.
Hosted macOS builds require an explicit manual Quality dispatch with
`include_macos`. Native Metal qualification and performance remain manual.

Run `bash scripts/local_quality.sh BASE_COMMIT` in a disposable checkout on
the M2 Max before signing. This covers Python 3.11 and 3.12 and the live Mac baseline.
Run native checks separately in the signing checkout as described above. Build with the pinned toolchain using `make native` and `make desktop`,
then check the distribution checksums in `dist`. A disposable Linux checkout
can replay the Linux jobs with the same script if Actions is unavailable.
Keep both physical Macs off the GitHub runner pool. The release owner runs
the signed client checks below locally.

Use `scripts/publish_mac_site.py --tag TAG --image IMAGE --local-macos` on Apple silicon. The publisher downloads the GitHub asset, verifies its digest and runs the distribution checks using the signing revision in a fresh checkout and home. The receipt records local verification. This exercises the installed OS, without provisioning a separate macOS VM. The optional hosted path uses `--run-id` instead.

Download the public DMG and `website-provenance.json` from GitHub after promotion. Check the public digest and run `scripts/site_evidence.py --tag TAG --image IMAGE --receipt RECEIPT --deployed` at the recorded website commit.

### Required performance reports

Every approved workflow waits for fresh IQ1 inference. Read the job summary or
download the mac-performance-RUN-ATTEMPT artifact for the raw synthetic cases,
Markdown report and JSON grades. The measured engine comes from the reviewed
signed installer, which can differ from the checkout undergoing CI. Simultaneous
jobs waiting on the same commit and event can share a new run. A rerun always
requires fresh evidence. Missing or invalid measurements block the job.
During enrollment, CI labels M2-only coverage explicitly. Once the M1 Pro
answers its first IQ1 probe, both machines are required. Distribution and
tagged checks always require both physical Macs.

The owner runs a trusted copy of scripts/live_ci.py with --poll ROOT every
30 seconds on the M2 Max. Stage a private archive of a reviewed commit, its
locked Python environment, the matching signed DMG, iq1-research-v1 and the
local guard.py launcher in ROOT under ~/.local/share/evonwork-live-ci. The
guard serializes experiments and enforces local resource limits. Refresh the
archive and installer together after reviewing each new qualification.
The controller reads approved job IDs via gh and publishes validated synthetic
cases as Git blobs linked by owner-authored commit statuses. It does not
download workflow code or execute PR commands. Hosted jobs regrade the
evidence against the current installer and check the workflow attempt and time.

For local Mac CI and promotion, run from a reviewed checkout. The local
quality script and publisher write .build/live-performance-report. Portable
Linux checks and make performance-report regrade stored evidence separately.
Install the restricted M1 Pro probe with scripts/package_m1_inference.py
under the dedicated non-admin account. It accepts fixed IQ1 operations,
pinned weight shards and signed EvonWork images only.

For signed first-call qualification, use the same paired, restricted SSH
command with `iq1-tools SHA256 SOURCE TAG` and the exact DMG on stdin. The
collector verifies the image, Apple signing team, app identity, tag and
commit before starting the fixed workload. No scripts, paths, prompts or
options are accepted over this channel.

Before that request, the release owner stages data under
`~/.evonwork-ci/accuracy/<DMG SHA256>/` on the non-admin Mac. Include
`performance.json` from its independent paired run, the verified upstream
binary as inert `server.audit`, the frozen `.build/matrix-bfcl/` data, and
`source.json` with the candidate commit and the Git checkout SHA-256 of
each measured script keyed by repository path under `files`. Freeze a
prospective `study/plan.json` with workload `mac16-lts-first-call-v1`,
the exact installer identity, the inputs in `signed_cohort.INPUTS` and
command `["iq1-tools", "{output}"]`. Keep the plan and digest on the
controller. The collector hashes the installed scripts and directly calls
the reviewed measurement function. It never executes a command from the
plan. Archive `study/attempts/first` even on failure and regrade it using
`make perf-tool-accuracy-lint TOOL_ATTEMPT=...` on the controller. A second
request for an existing attempt is refused.

For M1 Pro startup triage only, use the restricted command
`iq1-startup SHA256 COMMIT TAG` with the same signed DMG on stdin.
Wait for other experiments to finish. The probe checks memory pressure and
GPU headroom before hashing weights and before loading the model. It records
gateway readiness separately from a streamed answer and graded tool check.
The `installer-startup-v1` report cannot satisfy paired performance acceptance.

Starting with v0.12, run the cold cases and the continuation cases serially
in separate processes with fresh private cache directories. Retain the Work
preset and the exact signed image for both. [Shared static tool prefixes](https://github.com/flyinweb/evonmaxinfer/issues/38)
can survive a user change. Require a separate primer and zero initial hits
for each suite. Keep follow-ups on their original process. Record both runtime
IDs and memory guards and report the higher peak. Never subtract static hits.

After v0.11.1, the publisher requires two graded ledgers for the exact signed
installer. The release receipt pins their hashes. Run the following on each
physical Mac from the reviewed checkout with the new qualification JSON,
the final DMG and the two verified MemoryLake-Agent-IQ1 shards already present.
Set ROLE to `m1-pro-16` or `m2-max-96` and use a fresh path for each attempt.

```sh
uv run --locked python scripts/measure_mac_performance.py --role "$ROLE" \
  --image "$IMAGE" --weights "$WEIGHT_DIRECTORY" --output "$ATTEMPT"
```

Retain unsuccessful attempts. Review each completed synthetic workload
transcript for unintended data before committing it at
`website/public/assets/releases/TAG/performance/ROLE.json`.

The report regrades both independent zero-hit actions after a long primer
and both cached continuations with exactly 1,024 new tokens. It checks tool
arguments, receipts, follow-ups, memory and stream completion. For new signed 0.12+ releases, require both Agent and Code to finish
within 100 seconds each on physical M1 Pro 16 GiB and 50 seconds each on M2
Max 96 GiB. Every exact 1K increment must exceed 30 output tok/s. Compare
unrounded values per case. Keep valid samples in the report and block
promotion on any miss in the installer or live results. Preserve earlier verdicts. These cases cannot establish a tool accuracy rate or a new public
record. The separate performance journal and installer protocols still apply.

### Two physical Macs

For new drafts the owner runs promotion from the 96 GiB M2 Max. Keep the
16 GiB M1 Pro on the LAN with Remote Login limited to a dedicated standard user
named `evonci`. Do not install a GitHub runner, release credentials or signing
keys there. Use only owner-reviewed release code. Keep third-party changes
behind manual owner approval before any execution on either Mac.

1. On the M2 Max, create a dedicated key with
   `ssh-keygen -t ed25519 -f ~/.ssh/evonwork_m1_ci`. On the M1 Pro, install a
   reviewed copy of `scripts/mac_client_check.sh` as
   `~/.ssh/evonwork-client.sh` for the test user. Prefix the public key in
   `~/.ssh/authorized_keys` with
   `from="LAN_CIDR",restrict,command="/bin/sh ~/.ssh/evonwork-client.sh"`
   and a space. Substitute the trusted subnet for LAN_CIDR. Use permissions
   700 for the directory and 600 for both files.
2. On the M1 Pro, read the local hostname with `scutil --get LocalHostName` and
   the host fingerprint with `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`.
   On the M2 Max, run
   `python3 scripts/mac_pair.py pair evonci@NAME.local SHA256:FINGERPRINT`
   with those values. Pairing checks the fingerprint before login and changes
   the pin only after verifying the account and hardware. Recheck both hosts
   with `python3 scripts/mac_pair.py inventory`.
3. During draft promotion the publisher sends only the reviewed DMG to the M1 Pro
   over SSH. Each Mac verifies the digest, signatures, Gatekeeper assessment,
   app identity, offline client self-test and Work CLI startup. A missing or
   failed check blocks promotion. Keep local attempts in
   `.build/mac-pair/attempts.jsonl`. The release receipt records both results
   under `mac_clients`. Site-only updates replay the original evidence.

These are distribution checks. They do not launch inference or measure model
performance. Keep real-model qualification and performance studies separate.

## Checks on a release tag

The Git tag identifies the client source used for signing. The installer digest,
screenshots, update feed and qualification are committed after signing. On a Mac
tag push, CI downloads `website-provenance.json` from that release and verifies
the client tree, source commit, installer digest and qualification checksum.
Only `website/`, `README.md` and `CHANGELOG.md` come from the recorded website
commit in the disposable checkout. Tests, packaging code and the client stay at
the tag. Missing evidence or a mismatch fails the job. Branch and pull request
checks use their own checkout, and the published-release job verifies the live site.

## Interface acceptance

From 0.10.3, run `make ui-lint` on the clean Mac client commit before signing.
The browser checks visit every Server destination and the Work reconnect view
at 720 × 460, 1280 × 810 and 1512 × 942 in both appearances, using WebKit and
Chromium. They check control clipping, center hit targets, overlap, heading
contrast and scrolling. Register new pages in `scripts/ui_audit.py`. Native
checks compare the WebKit bounds to the available AppKit content rectangle
after resizing, mode changes and full-size content transitions. The optional
Spaces test below is separate. A skipped or missing browser case invalidates
the signing check.

After 0.10.3, Work has a separate release requirement. Before signing,
WebKit and Chromium exercise the Work shell, model activity, chat storage
and permissions with an isolated editor fixture. A deliberate overlay must
fail the nested hit test. The fixture cannot qualify a signed client.

During `scripts/capture_mac_release.py`, the installed Work client must
render home, sidebar, a long unsent draft, loaded plugins, automation tasks,
the completed file-read chat, its trajectory, model activity, chat storage
and permissions. Check each at all three sizes in light and dark mode.
Inspect the collapsed sidebar on desktop and the open drawer at 720 pixels.
The probe checks each visible control inside Work and projects its center
through both frames. Keep local screenshots under
`.build/ui-signed/TAG/work/`. Only measurements and image digests belong in
the public `work_navigation` record. A missing state, blocked control or
changed screenshot invalidates review. Register new Work states in
`scripts/work_audit.py` and capture them before adding a release.

After `scripts/capture_mac_release.py`, inspect every full-size PNG in
`.build/ui-signed/TAG` and `website/public/assets/releases/TAG`. Compare
the public roles with the preceding signed gallery using the changed pixel
counts in `capture.json` as a guide. Investigate every unexpected difference.
After review, run `uv run python scripts/ui_audit.py --approve TAG` and
`make release-lint`. A new image, a missing route or a different installer
requires a new review.

In the 0.2.0 setup wizard, the page fitted a 1280-pixel window while a checkbox occupied 319 CSS pixels and its label extended 68 pixels past the field. The page-level overflow check passed. In a delayed estimate, a user could type 32768 into the next field and see it revert to 65536 as focus moved back to the checkbox. These failures require checks on individual controls in the middle of an interaction.

For a reported visual defect, reproduce it in the same workspace, engine state and window width. Record the old measurement or capture, apply the fix, then exercise the actual control with a pointer and keyboard. Review the signed build at normal viewing size.

| Surface | Acceptance |
| --- | --- |
| Model setup | The DFlash2 checkbox keeps its native width. Its text stays beside it, inside Configuration, with the checkbox center inside the label’s vertical bounds. At 1199 CSS pixels the enabled, unchecked Q4 option fits on one line. The Download connections and Weight package selectors have the same rendered height within one CSS pixel. Selecting Q3 disables DFlash2. Updating the estimate preserves focus and typed values in the next field. |
| Work and Server | The native title bar reserves space after the traffic lights and between the two choices. Both labels and symbols remain legible in windowed and full-screen views. The whole tab responds to clicks and keyboard selection. |
| Server commands | Offline, restartable and externally managed engines expose the corresponding action and accessible name. The desktop toolbar stays compact. |
| Ready profiles | From Usage, open the toolbar list offline and online. Confirm that paused downloads and drafts are absent, the running profile is marked, and Cancel leaves active requests untouched. A confirmed switch must submit one reviewed command bound to the original server and the selected profile revision. |
| Slow startup | Hold the start response and click twice. Only one command may leave the client. Check elapsed time, wait, load, verification and recovery across Server pages. A failed start must keep a visible explanation after the dialog closes. |
| Settings | The window material shows around the rounded setting groups in both color schemes. |

`make ui-web-lint` runs WebKit and Chromium at 320, 390, 800, 1024, 1199 and 1280 CSS pixels. Install the browsers once with `uv run playwright install chromium webkit`. Set `EVON_VISUAL_EVIDENCE` to a directory to retain the screenshots. On macOS, `make ui-lint` also opens a real AppKit window and exercises its title bar at two widths. Required pull request checks run both parts.

The native test also renders the picker against opposite-color hosts and checks
both labels for contrast. On an unlocked Mac, set `EVON_TEST_FULLSCREEN=1`
when running `make desktop-toolbar-test` to exercise the actual transition.
Check that both modes respond in full screen and remain readable after exit.
Record the full-screen result separately. A detached view alone cannot verify
the macOS window transition.

The release gallery records the signed image digest, measured Model setup geometry and Settings appearance. Releases after 0.2.1 also record the unchecked Q4 row at 1199 CSS pixels from the signed client. Opening the screenshots catches aesthetic issues that fit inside otherwise valid bounds. Daily interface fixes use the signed usability qualification described in [the release rules](../AGENTS.md).

### Qualifying a Mac with 16 GB total

Start the signed installer on the system under test. In **Server → Model setup**, record the detected installed memory, the recommended model, the engine limit, the SSD weight size and the memory left for macOS and apps. Run the [disk-backed model and Work check](../docs/model-setup.md) with the pinned IQ1_S files. Keep the per-call status, both Work turn times, peak API and worker resident memory and the system swap samples.

The qualification record names the exact installer and identifies a physical Mac, a macOS guest or a larger Mac with an engine limit. Attach the measured report, the Model setup recommendation and the Engine ready capture to the release gallery for a whole-system 16 GB run. The publisher verifies their digests. A physical hardware claim also requires the nonvirtual hardware identifier from the machine that ran the checks.

### Signed self-check evidence

From 0.6.0, run the signed client capture with a live local endpoint. The
capture opens Self-check after the restart and requires a streamed answer,
two tool requests, a fresh receipt and a verified current engine. Compare the
downloaded JSON with the latest entry in the disposable workspace. Reject
local paths, credentials or a raw runtime ID. Publish the screenshot and
check statuses in the gallery. The endpoint cannot verify files. The overall
report must remain partial even when both live tasks pass.

For the 0.6.0 reader change, pass the pinned GGUF snapshot root as
`--paged-library` to `scripts/qualify_mac_release.py`. Keep the actual host
memory, the engine limit and peak resident bytes in the qualification.
