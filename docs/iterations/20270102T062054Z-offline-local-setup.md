# Return from another engine to offline Model setup

## Prior result

The [Playground result](20270102T060940Z-playground-functions.md) identified
seven names to investigate. The first is confirmed. A real WebKit click on
Set up this Mac returned HTTP 404 on the preceding Rust development bundle.
The screen stayed on Connected to a different engine and reported Unknown
console endpoint. The other six names remain leads.

## First principles

Supported — A user should not need a running local model or its owner key
to reach the page where that model is configured. The test left the local
listener offline throughout, checked navigation against the actual endpoint
and checked authorization at both listeners. Inspecting the first successful
capture also revealed a stale Connected notice despite the offline header.

## Occam

Supported — Restore the existing saved loopback address and private owner
key through the same guarded endpoint replacement as Test and connect.
Only the explicit connection test requires a successful models response.
Persisting a temporary credential or waiting for a worker to start would
add risk and unnecessary steps. No new store, worker or background task.

## Pareto

Partial — This was a reproducible dead end on a path back to first local
setup. One missing handler blocked the entire action. Fixing it takes priority
over studying additional protocols. How often users take this route and how
much time this saves on a 16 GiB Mac are unmeasured.

## Decision rule

Starting from 5be5fc0, use two isolated loopback listeners and a private
workspace. Require one click, HTTP 200 with the saved address only, a visible
offline setup page and the same address after a fresh host process starts.
Require no credential crossover, no temporary key in settings, no generation
or model files and no stale connection winning after the switch. Reject
caller overrides and invalid stored destinations. Revert the switch if any
of these fail. After the first screenshot, also require a selection notice
that does not claim the offline service connected.

## Results

M2 Max, 96 GiB, Rust 0.12.0 development host with empty PATH. The failing
click became HTTP 200. The test checked the saved URL and blank credential
field twice. The local listener received six requests through the switch
and three more on reopen. The alternate listener received four and zero
respectively. All 13 were status or model-list GETs with the expected
credential. No temporary key appeared in settings, and neither the model
directory nor a ready record was created. Three invalid saved addresses
and two attempted request overrides returned 400. A delayed connection
probe returned 409 after local selection, which remained in effect.
A separate waiting socket saw no connection from the selection handler.

The final WebKit screenshots show Selected this Mac for model setup, Server
offline and the IQ1 choices. Reopening retained offline setup. The visible
weight warning is expected with empty storage. Its next step still needs
verification. The screen manifest binds the failed, intermediate and final
captures. The Rust checks passed 30 unit tests and seven ordinary console
tests, then the one packaged Harness test excluded from the ordinary run.
All seven WebKit development cases passed without skips.
The separate shared UI regression passed native checks and 127 browser
tests. The XML contains 127 cases with zero failures, errors or skips.
The UI stamp matches 8f32ca5. These fixture checks do not qualify a release.

## Failures and limits

The original 404 is in ew-local-before. The first seven passing WebKit
cases missed the stale toast shown in after/restored.png. Requiring a
local selection notice failed on that intermediate bundle. The rebuilt
client replaced the notice and passed the same check. These attempts are
retained separately. The experiment used synthetic endpoints and a real
WebKit browser. It did not test actual model downloads, inference, signed
installation or 16 GiB hardware. Resource costs and adoption are unmeasured.
No release, upstream change, real user data or performance trial was involved.

## Decision

Keep — Retain the offline recovery path on the development branch.
A successful selection does not establish readiness. Production packaging,
the remaining Rust migration and full qualification are still outstanding.

## Next test

With no IQ1 files, does choosing Prepare and start lead to a usable way
to save a profile before any download? The restored screen shows Cannot
start this configuration. In a fresh private home, follow Review configuration
and Save profile, compare the name and choice to storage and reopen the host.
Require one recoverable profile, clear next steps, no startup, no unapproved
network request and no false readiness. If the action is unreachable or
misleading, repair that path using the existing preparation controls. Retain
the other compatibility leads including owner key changes for later checks.

## Evidence

Source `8f32ca512637c2864ac1664bd1dda6cb2cefbf86`

Development host SHA-256 `455fbb14b6a96018772c067320852dc06e20c10cbb7c2a06166ff49ce2d278cb`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-local-all | `9f73ca06803ddc073df7075a5dbc52953b5ad72e41b938cf8e4abf1df7b95cbf` | 30 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 7 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-local-before | `8d80134146064fa99f4d1f61c294b19540d6a42f8067af7045322508e8deb5f0` | 0/1 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-local-dev | `94269ae21d8a16b6303451423208e1faf04dddeed72def5ebd63f65bfed0d5bb` | No test totals |
| ew-local-final | `6e7e824392142858a24c70925452aa506983bcfb3a8171468a5ef6efb4ee339d` | 7/7 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-local-first-host | `ac8e4483e17c9f32ee55f90f08d87458ce3e7d0e0fd35f35a71ed77d8f08ecc8` | No test totals |
| ew-local-full | `cf1aae45970023015881c7c5ebae13adda89183ec7361673e699f267005b620b` | 30 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 7 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-local-guard | `535bc14e1c6078bf5020b903acb475a39d618979b9c8774f3918b4b268a48307` | 1 pass, 0 fail, 0 ignored, 0 measured, 7 filtered |
| ew-local-plan | `3a9f40d9d4eeac588c9014c54c100ea18a2c9e58b74ec22ec70c1e25ec8caade` | No test totals |
| ew-local-rebuild | `6d1d57c3894908601872e6a6c3edc7ce5d006d61b6362a9ba1e7b1f232bb7948` | No test totals |
| ew-local-screens | `70fff693f8fb8c70446056efd71d45018ed47b887ae346aa6ab41bd4bf2b0dae` | No test totals |
| ew-local-stale | `78356ca6b82584cbbdf475a0e7ec36a96e2c975fde5497b7de9b5e8d1a16e564` | 0/1 pass, 1 fail, 0 cancelled, 0 skipped, 0 todo |
| ew-local-ui | `155bc8a70bcdfd8900eb9733807330f9a2a8333d885b30987fa65e3ccf2637d0` | No test totals |
| ew-local-ui-passed.json | `76967ac0d07033d6bf83585d86f3919b48a8d8843535e4df83c089cc31831825` | No test totals |
| ew-local-ui-tests.xml | `8fa78274680009aeec96c6f9d0d7b2823db178bd80c411e959292ed6a2c75ace` | No test totals |
| ew-local-webkit | `40e0c9e93c1c48b833563b8a7dcf3412c3cadc9a8d8907a52d9d46c4a300f9b8` | 7/7 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
