# Work preview and Office efficiency study, 2027-01-01 UTC

Control 15afdb3 uses a fixed 160 ms delay in the local WebKit probe. Run
scripts/check_work_browser.mjs with the same disposable M2 Max staged harness,
private loopback fixture, prebuilt helper and 1024 × 720 viewport for both
versions. Alternate three pairs using the original static HTML, update and
overflow repair steps. Keep every result. Compare median plugin wall times
for the local click, first capture and repaired capture. These are source
diagnostics, not user-visible model latency or signed installation results.

Try bounded stability checks and prepare read-only page context during
settling. Keep the change only if the median sum of the three steps falls,
the existing checks pass, delayed updates and continuously busy pages are
handled, and there are no stale clicks, duplicate actions or network leaks.
Keep model inputs, tool schemas and permissions fixed. Never issue speculative
actions. Further engine speculation needs its own upstream evaluation.

For Office, replay the existing signed Build 32 first-attempt logs for
instrumentation only. Preserve the original grades. For the next candidate,
use all 14 Chinese tasks in examples/work-business through the installed
application. Record submit-to-completion, launch, streamed request time,
time waiting for tools, repeated equivalent calls, receipt errors and strict
delivery separately. Do not infer device utilization from client clocks.
Keep the independent signed input, workspace and verified response gates.

## Development observations

On M2 Max the control and candidate used cloned copies of the same staged
harness and helper. The initial smoke pair summed to 581.58 and 330.83 ms.
After checking target labels and disabled state, the three matched pairs
gave the following plugin milliseconds. Each sum excludes page opens and
the model. The samples do not establish a tail distribution.

| Pair | Control sum | Candidate click | Capture | After repair | Candidate sum |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 572.57 | 124.30 | 101.77 | 104.66 | 330.73 |
| 2 | 579.54 | 124.83 | 104.94 | 99.22 | 328.99 |
| 3 | 560.20 | 124.74 | 108.96 | 101.39 | 335.09 |

Keep the candidate for signed testing. The extra delayed update test first
failed because the assertion included the snapshot footer. Checking the
counter on its own line confirmed one update. A busy page withheld controls,
an old reference was rejected and the loopback audit saw zero unauthorized
requests. A settled DOM cannot guarantee a finished canvas or predict an
unannounced future timer. Retain a conservative grace interval on canvas,
initial open and unchanged actions. Signed verification must cover busy and
delayed pages. See [upstream contract review](https://github.com/flyinweb/evonmaxinfer/issues/52).
