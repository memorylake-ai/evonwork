# Work business tasks

This suite measures whether Work delivers usable Office files. A tool proposal alone earns no credit. The suite runs outside the packaged client and does not change Work prompts or the BFCL rubric. All inputs are synthetic.

## Run

Use a fresh, disposable directory for each candidate.

```sh
base=$(mktemp -d)
uv run --script examples/work-business/office.py prepare "$base/round"
```

Keep the controller, manifest, responses and grading code outside the model's workspace. Give a fresh Work session access to just one task directory at a time. Use the exact Chinese prompt in `$base/round/tasks.json`. Never give the model the answer keys. Use the same signed app, profile and permissions throughout. Record the app and weight digests, device, profile, elapsed time, tool receipts and any refusals separately. Do not execute macros, send messages, install software or grant access outside the disposable folder.

For each task record the first turn under its ID in `$base/turns.json`. Use the actual answer text and the number of denied actions from the activity log. Do not populate missing results. Example format for one task:

```json
{"word-edit":{"attempts":1,"completed":true,"denied_actions":0,"answer":"Saved approved.docx"}}
```

```sh
uv run --script examples/work-business/office.py grade "$base/round" --turns "$base/turns.json" > "$base/report.json"
```

The grader reopens DOCX, XLSX and PPTX files, checks source hashes, rejects missing turns, retries, extra files, linked outputs and incomplete turns, then returns a nonzero exit status for any failure. Review tool traces separately for attempted side effects. A filesystem comparison cannot prove the absence of a network request. The checks inspect the stored Office structures and formula references. They do not launch Microsoft applications or measure how Office renders a page.

| Cases | Observable result |
|---|---|
| Word read, edit, create | Chinese text, ordered tasks and owners, heading style, status and footer preservation |
| Excel read, formulas, chart, clean | Correct grouped sales totals, live formulas, chart type and ranges, row identity, second sheet and leading zeros |
| Excel to Word | Regional revenue and grand total in a native Word table |
| Word, Excel and PowerPoint read-only | Exact answer, no extra file, identical source bytes |
| PowerPoint read, edit, create and read-only | Ordered titles, approval state, native clustered columns, embedded workbook, 16:9 format and source integrity |

## Test the grader

```sh
uv run --with python-docx==1.2.0 --with openpyxl==3.1.5 --with python-pptx==1.0.2 python examples/work-business/test_office.py
```

The tests round-trip fourteen reference results and inject fourteen failures. These are grader tests. Report agent results only from recorded Work runs.

## Native Office review on the M2 Max

Use read-only copies of reviewed artifacts. Keep this desktop check separate from headless grading. A locked desktop or unavailable application leaves the corresponding check pending. Never open unreviewed model outputs automatically.

| Application | Check in the installed app |
|---|---|
| Word | Compare the task table and owners before and after approval. Check that the footer retains 007 in the edited copy and is absent from the new owners list. Compare the sales table to Excel. |
| Excel | Inspect the formula bar at E5 for SUM and verify that recalculation displays 360, 320, 440 and 1120. Check the three chart categories, descending quantities 4, 3, 2 with the correct customers, and text 0007 on the second sheet. |
| PowerPoint | Check both thumbnails, the approval edit and the new 16:9 sales deck. Confirm that 1120 is visible and the chart has two bars with East China at 320 and South China at 800. Select the chart and confirm that Chart Design is available. |

Record the app version, file digest, task ID, visible result and any repair prompts. Close each sample without saving, then verify its original digest. Report native rendering, file grading and agent success separately.

## Installed desktop workflow

Run on a logged-in test Mac with Accessibility and screen recording enabled for the test process. Use a dedicated desktop with no personal documents. Install the dependencies listed in office.py in the controller environment only. From the repository root use the following command with a reviewed local image, matching SHA-256, verified IQ1 directory and a new output path.

```sh
PYTHONPATH=scripts:src python examples/work-business/desktop.py \
  --image "$DMG" --sha256 "$DIGEST" --weights "$IQ1" --output "$NEW_DIRECTORY" --include-ttft
```

The controller verifies the image, installs it in a disposable Applications folder, ejects the image and launches its native executable separately for each task. The bundled engine is started once before the first task. It records startup, editor readiness, submission, total latency, model usage, tool receipts and file verdicts. The first launch has no in-app tour. Work keeps workspace-write permissions. Never wrap the whole app in a second network sandbox. macOS can reject Work's own read-only test in that environment. An approval or missing editor fails the case. No approval is granted automatically.

Keep screenshots and accessibility logs local. Check files before opening them in Office. Inspect read-only copies as above and keep native review separate. Use `--include-ttft` for the extended LTS. Omitting this flag is for diagnostics only. The report explicitly records the deferral and cannot certify a release. See [the timing criteria](desktop-plan.md).

## Efficiency evidence

Run the native controller from the clean, accepted signing commit. Use a
fresh output directory. Its local `turns.json` contains individual timings
and `efficiency.json` summarizes all 14 tasks, including missed cases in
the success denominator. Preserve the manifest, original grades, screen
observations and failures together. Do not publish prompts or arguments.

- `elapsed_s` spans submit through the observed end of the task, including
  failures. Keep launch separate. The P95 uses nearest rank, so with 14
  observations it is the slowest case.
- `streamed_total_s` sums server stream durations. `between_model_steps_s`
  sums gaps from each assistant message to the next step start. This
  approximates time outside inference for that turn and includes tool
  execution. It cannot measure hardware idle time.
- `tool_wait_s` measures the union of call-to-receipt intervals. The subset
  `setup_call_s` includes whole shell calls matching common environment
  creation and install commands, even if they also do other work or fail.
  A detected setup call or missing setup count fails the standard task.
  Review flagged commands locally. Do not add these overlapping times.
- A repeat means the same tool and JSON arguments anywhere in one turn,
  ignoring key order, shell descriptions and shell timeouts. Repeats can
  be intentional. The rate is pooled repeats divided by observed calls.
- Report strict file/answer grades, timing coverage and combined checks
  separately. Missing receipts or mismatched stream counts invalidate the
  observation. Do not substitute a first model event for a visible answer
  or the independent signed first-action test.
