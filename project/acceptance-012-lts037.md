# EvonWork 0.12.0 candidate with EvonMaxInfer v0.1.37-lts

Plan recorded 2026-12-30 UTC before client measurements. Follow the [full
acceptance procedure](release.md#full-acceptance-for-the-evonmaxinfer-transition).
The control is the frozen EvonWork 0.12.0 installer at fdc9ba7, SHA-256
`67dc2d1c243aa342f211d905256755c4029b260da8606557ddfc8868574f144b`.
It failed with v0.1.25-lts. Keep its verdict and cases separate. This is
installer qualification. No new public speed record is proposed.

## Change and inputs

Pin [v0.1.37-lts](https://github.com/flyinweb/evonmaxinfer/releases/tag/v0.1.37-lts)
at `858e460fff8d195f0db78307531330bada6f8629` for prefill, exact prefix reuse
and native tool parsing. Keep the published IQ1 manifest, both shards, one
slot, 12 GiB engine cap, 32,768 context and 4,096 output ceiling for paired
measurements. Use the unchanged evonwork preset. Freeze the source, installed
binary, signed image, weight and dataset hashes in each run. Retain the
[previous first-call protocol](../docs/performance/experiments/mac16-lts-first-call-025/plan.json)
with fresh candidate identities and the decisions below. Never send the
reference answers or execute proposed BFCL calls.

## Decision

- On physical M1 Pro 16 GiB and M2 Max 96 GiB, record startup independently.
  Check visible post-readiness Work TTFT across presets, plugins and restarts.
  The two upstream five-shape ledgers measure a different stream boundary.
- Run the frozen Agent and Code inputs separately with zero initial hits.
  Each must yield the correct complete SSE action within 86.0 seconds on
  M1 Pro and 44.0 seconds on M2 Max. Validate receipt reuse, exact 1,024
  new tokens, recall and over 30 output tokens/s for each continuation.
- Grade the first call for all 200 BFCL multiple cases and all 30 independent
  negative controls per Mac. Require at least 186 correct calls and all
  controls complete with no proposed actions. Keep all failures and partial
  runs. Finish independent cohorts even when an earlier metric fails.
- Run the full release checks, including the signed browser click evidence.
  Hold promotion if any check fails, lacks evidence or uses a different
  installer. Do not pool hosts, average away misses or retry to replace a score.
