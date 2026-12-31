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

The grader reopens DOCX and XLSX files, checks source hashes, rejects missing turns, retries, extra files, linked outputs and incomplete turns, then returns a nonzero exit status for any failure. Review tool traces separately for attempted side effects. A filesystem comparison cannot prove the absence of a network request. The checks inspect the stored Office structures and formula references. They do not launch Microsoft applications or measure how Office renders a page.

| Cases | Observable result |
|---|---|
| Word read, edit, create | Chinese text, ordered tasks and owners, heading style, status and footer preservation |
| Excel read, formulas, chart, clean | Correct grouped sales totals, live formulas, chart type and ranges, row identity, second sheet and leading zeros |
| Excel to Word | Regional revenue and grand total in a native Word table |
| Word and Excel read-only | Exact answer, no extra file, identical source bytes |

## Test the grader

```sh
uv run --with python-docx==1.2.0 --with openpyxl==3.1.5 python examples/work-business/test_office.py
```

The tests round-trip ten reference results and inject ten failures. These are grader tests. Report agent results only from recorded Work runs.
