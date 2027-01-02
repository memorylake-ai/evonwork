# Bind login startup to the reviewed local profile

## Prior result

The [desktop isolation check](20270102T102420Z-rust-isolate.md)
removed the core Python package from the desktop. The Rust CLI at
ecc1484 had no service command. Status, start, stop and disable all
returned the host usage error in a private home. Settings reported
the feature unavailable. Leaving a local API running after quitting
the app still requires a separate owner.

## First principles

Partial — A login job must start only the selected, authorized local
server. A successful registration says nothing about a usable reply.
Verify the installed definition, launchd identity, PID, selected
profile, revision and local credential before entering the existing
serve path. Check rollback against the actual SQLite rows and files.
The operating system and real model remain unqualified.

## Occam

Supported — Reuse the profile review check, existing local settings,
owner key, CLI alias and foreground worker. The plist names only
the app CLI and state directory. One selection digest pins approval
without serializing a second copy of the launch arguments or secret.
Use the same plist 1.10.5 serializer as the desktop dependency tree.
A separate helper daemon would add another process and update path.
Reconsider the system registration API if launchd identity cannot
be established reliably on supported Macs.

## Pareto

Partial — A missing ownership boundary blocks the entire opt-in
background workflow. Preventing an unauthorized restart matters
before wiring the Settings control. The failure is reproducible in
the development host. The share of users relying on login startup,
memory cost and time saved are unknown.

## Decision rule

See ew-job-plan. Use one private home per case, a control fixture
and two small shard stand-ins. Require one bootstrap for repeated
start, the exact bundled CLI, no bearer key or interpreter in the
job, refusal of stale selections, zero foreign removals and no
false enabled state after failed registration. Stop must preserve
the preference and disable must clear it. Block exposure on any
uncertain ownership or missing active-request protection. Keep the
40-tool contract and run the offline host and UI regressions.

The local macOS launchctl(1) manual dated October 1, 2014 describes
bootstrap, bootout and diagnostic print output. The launchd.plist(5)
manual dated July 30, 2019 describes RunAtLoad and SuccessfulExit.
Treat unfamiliar or duplicated identity fields as an error. The
simulator tests that rule and cannot establish actual OS formatting.

## Results

On one 96 GiB M2 Max development host, five isolated Rust cases
passed with a 16 GiB budget input. The successful fixture read back
the XML definition under a path containing spaces and an ampersand.
Two starts produced one registration. The login selection resolved
the reviewed release, local port, 32768 context and evonwork preset.
A revision change blocked re-entry. Stop and disable together issued
one unload. An occupied port, missing review, lock contention,
symlink and different default produced zero bootstrap calls.

Denied bootstrap and absent registration left no job or enabled
preference. An unknown inspection error failed closed. A SQLite
trigger cancelled the last write after simulated registration in
two cases. Both removed the new job and rolled back both rows.
Only the pre-existing definition survived. A foreign program, changed
definition and refused unload retained the preference and protected
the job. The one bootout attempt belonged to the refused unload.

Two isolated Python controls for manual cancellation and preserving
the last good selection passed. The development app with the feature
off refused all five service actions before creating a LaunchAgents
directory. A network-denied, empty-PATH host passed core-selftest.
The full selftest failed before staging the retained LTS, then passed
on the host and both CLI links. The isolated core had no Python runtime
or grading extension. Missing grading support failed explicitly.
The local ad hoc signature and staged file manifests verified.

The final Rust suite passed 61 unit and 10 console tests. The one
ignored Harness reconnect case passed separately. WebKit passed
13 cases and the native window host passed 2. In work-standard.png
both distinct fixture responses and the memory navigation entry
are visible. The two captured requests each listed 40 tools and
included zero then one saved fact. No saved-fact notification is
visible in this final frame. The review binding and both Clippy
configurations passed. These checks establish no inference timing.

## Failures and limits

An early cargo check caught the missing CLI entry while wiring the
module. The four original controller checks overlap the final five.
The added cancellation case covers a failed transaction with both
new and pre-existing definitions. A user interrupt during bootstrap
and recovery from process death remain untested. The pre-existing
unused native preferences parameter warning remains.

The serializer adds eight packages to the core lock. The feature
is disabled by default. Neither the simulated job nor the default
development application establishes that a real login can run the
model or safely interrupt active work. No account jobs were touched.
Unmeasured during migration were latency, memory, swap, storage cost,
physical 16 GiB behavior and model quality. No production signing,
paired inference or release ran.

## Decision

Keep — Retain the control implementation for isolated development.
Keep registration disabled in the packaged host and Settings until
verified shutdown and real login qualification. Reject any path
that stops another process, loses a request, leaks credentials or
automatically selects a changed profile.

## Next test

Build the stop handshake against a private local service with an
active ticket and another with a changed runtime identity. Require
both to reject stop without an unload. An idle matching service must
block new admissions before unload and reopen admission after a
refused stop. If this cannot be proven, keep the feature disabled.

## Evidence

Source `51ee297ddf06329eaee6eb678ff8afc435ac01b8`

Development host SHA-256 `ca76c10b02ec4d0c324bcff599f9969840dba83a2cd957070a65e3ea949eedbd`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-job-before | `2e42c868eee8f4357786305c28277f7ee2bc4a883ce815e1aa039d8cf507ccd0` | No test totals |
| ew-job-bundle | `b8f12fe37f7ecaf4d42c9097a36b8beb9fa017061f8f79f1a3884eeccacbff55` | No test totals |
| ew-job-clippy | `a41051563a4cb5fc1b1bcdd9aa0ba28ca80f7736d629d90cc138218756e8e3a9` | No test totals |
| ew-job-control | `471c77f65875e4c272e08d0f1104f654c2ee63bed8cefdd055594fbb60385d29` | No test totals |
| ew-job-early-check | `08439a0038acce083bec5adbd97c0725f644b2c3cccda3f3bf5fe057775bf1a1` | No test totals |
| ew-job-full | `ab21a62194278374a378e5378c2d7ec1de137ed80e9afaac7797a01a7cda7974` | 61 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-job-initial | `bd9d4e55ee6c91afec2e8e1714f185e0cadd031671504d1144bae6e83593186f` | 4 pass, 0 fail, 0 ignored, 0 measured, 56 filtered |
| ew-job-lint | `39e33a08583f15699ca75e0fe64fd5d615020b6db3909dd8abb988ab4c55097b` | No test totals |
| ew-job-native | `1adc3bb712993b2b27f3bd9593be2433eec8690aa72c05a530d6b68c798bc807` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-job-plan | `abbc09b7cdaa22dd5544460f30b82582cfd5fb0fb3bcf88494bad985e3f72786` | No test totals |
| ew-job-screens | `e5ee4082ce85809d00b989044736a1ce0d8e170134dad2e6a34bc712171e56ed` | No test totals |
| ew-job-target | `79340bb9a91cf741a53fcd34e9f63e75f1ab09a6aecb1769f2889e7dcf792a56` | 5 pass, 0 fail, 0 ignored, 0 measured, 56 filtered |
| ew-job-tauri | `1924fe6589021da7b1f60b09fd6be7f1b371e85abb84fb33881e399864dc502a` | No test totals |
| ew-job-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-job-webkit | `cfe2af7295aac351823fea1929afdf29434dd3e839c52b7f7bda59f3232da88d` | 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
