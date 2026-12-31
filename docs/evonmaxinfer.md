# EvonWork and EvonMaxInfer LTS

The gateway owns user authentication, profile switching, usage and Work sessions. A private loopback process owns inference. The reviewed input is [v0.1.41-lts](https://github.com/flyinweb/evonmaxinfer/tree/v0.1.41-lts) at 328ec43d9cf203f2267991e26af2ca8199dbae7e. See the tagged [architecture](https://github.com/flyinweb/evonmaxinfer/blob/v0.1.41-lts/ARCHITECTURE.md) and [TTFT framework](https://github.com/flyinweb/evonmaxinfer/blob/v0.1.41-lts/docs/TTFT_FRAMEWORK.md).

## Engine supply and startup

Run `python3 scripts/engine_lts.py` with Python 3.11 or newer to stage the reviewed binary for local development. Both archive and executable SHA-256 pins live in `src/evoninfer/engine/lts.py`. The desktop signer re-signs the nested executable and refreshes the resource manifest. Preserve the upstream digests separately from the final DMG digest.

The packaged local desktop checks GitHub Releases on startup at most once per day after a successful check. Disable downloads in Server → Settings → Engine. The source-build equivalent is `python3 scripts/engine_lts.py --stage-update`. Traverse release pages, ignore drafts and prereleases, and select the highest numeric vMAJOR.MINOR.PATCH-lts above the approved version. Missing or ambiguous Apple silicon assets fail the check. Keep candidate archives inert. GitHub metadata alone cannot authorize execution. The release process pins the latest stable LTS in an isolated candidate and automatically promotes it only after all signed installer and paired Mac checks pass. No per-version confirmation is required. External contributions still require owner approval before local execution.

Check the private worker's model, exact version, authenticated native backend, contract, one slot and prefix status before sending user requests. Both IQ1 shards must match the signed catalog. Verify the expert mapping and open n-gram descriptor against the held inodes. An unsuccessful worker must exit before another starts.

## Weight ownership

EvonMaxInfer defines the weight set for each approved LTS. The release manifest binds `iq1-research-v1` to both shards and the optional delta. Require identical bytes in the tag, release asset and package. Compare the live authenticated manifest with the signed catalog at startup. Hugging Face and GitHub are file mirrors only. The client never follows a separate catalog branch. Only the matching package can be downloaded, verified or started.

For the next LTS, verify the upstream manifest against the reviewed release and update the engine and model pins together. Reuse existing files only after verification. A missing or incompatible weight set must block activation and leave the running profile alone.

Before approving a release, place its standalone `weights-manifest.json` and Apple silicon tarball in the same staging directory. Check the release asset digests against the published checksum files and compare the manifest with the immutable tag. From the project environment, run the offline review with the two verified SHA-256 values in lowercase hexadecimal.

```sh
python scripts/engine_lts.py --review-manifest "$DIR/weights-manifest.json" "$MANIFEST_SHA256" "$TAG" "$ARCHIVE_SHA256"
```

The review compares the embedded manifest with the standalone file byte for byte, checks both shards and the optional delta against the signed catalog and prints the executable digest. It does not install, run or approve the candidate. A changed package requires a separate review of the signed catalog.

## Work startup contract

Launch with `--ttft-presets evonwork --max-concurrent 1` and a private persistent cache. The engine ships eleven prefixes including the Desktop Standard base and session variants. Do not load a duplicate supplemental file. Before serving requests, verify both IDs, the SHA-256 of data/work-standard.json, one effective slot, warmup readiness and at least ten pinned and stored entries. See the [distribution review](https://github.com/flyinweb/evonmaxinfer/issues/47). Only the fixed system text and sorted 40 function schemas from a disposable, empty bundled Standard session are eligible. Never save a live conversation, memory, path or skill injection in this file. See [the 40-tool scope](https://github.com/flyinweb/evonmaxinfer/issues/46). The short chat prefix may not reach a 64-token checkpoint. Report actual cached tokens separately from adapter detections. Keep tool order, descriptions, schema and reasoning mode stable. Preserve the output-fit directive and scope private cache keys by caller, user and conversation.

For every change to session composition, prompt text, memory injection, tool catalog, plugin or harness, open a new issue in flyinweb/evonmaxinfer. Include sanitized before/after shapes, ordered tool names, expected warmup behavior and tests. Never post real conversations, client paths or secrets. Record the issue with `python3 scripts/check_work_ttft.py --issue NUMBER` and run `make work-ttft-lint`. The pull request check compares the review record with the base commit. See [plugin variants](https://github.com/flyinweb/evonmaxinfer/issues/30) and [structured output](https://github.com/flyinweb/evonmaxinfer/issues/31).

On M1 Pro 16 GiB and M2 Max 96 GiB, time startup and self-check separately. Once ready, start a fresh Work session for each preset and plugin combination. Measure from send to first visible nonblank text or a validated actionable tool call. Exclude role-only events, hidden reasoning and empty deltas. Include misses and failures. Verify tool arguments and the fresh result, restart the worker and repeat. Record swap delta, active core charge, cache counters and installer identity. A synthetic prefix replay cannot establish the end-to-end Work target.
