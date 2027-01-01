# Work startup diagnostic

Compare Playwright WebKit and Chromium on the same M2 Max. This isolates the
web runtime portion of opening Work in a development build. Keep the desktop
release and benchmark ledgers separate. No records or installer claims.

Use the optimized Rust host and the existing packaged Harness, loopback mock
model discovery (32,768 context, 4,096 output), no inference or API traffic
outside loopback, empty PATH, 1300 × 840 webview and a dismissed welcome guide.
Open a fresh profile, close the Rust host, then reopen using the same storage.
Run three pairs per browser, alternating browser order between rounds. Each
browser is already running before measurement. Start the clock before spawning
the host. Record launch URL, initial DOM, early input, Work start and ready,
iframe, plugin loading, socket, full editor and successful keyboard input.
Two animation frames approximate paint. Report medians by case and browser.
A missing editor or a failed input check invalidates the case and stays in
the log. Review the backend interval separately from the interval between
Work ready and full editor. A different engine can affect scripts, IPC,
scheduling, layout and painting, so a difference alone cannot be attributed
to GPU drawing. Prioritize reducing the largest repeatable delay. A native
rewrite needs separate evidence against a native implementation.

## Development results, 2027-01-01 UTC

[All 12 visits](startup-comparison.json) ran on Apple M2 Max. These are
milliseconds, three visits per cell. Columns are independent medians.
Early input and full editor indicate approximate visibility. The last column
includes the automation driver's wait, click and verified Chinese text entry.

| Browser and profile | Early input | Work start to ready | Ready to editor | Full editor | Input verified |
| --- | ---: | ---: | ---: | ---: | ---: |
| WebKit fresh | 177 | 1010 | 671 | 1756 | 1858 |
| WebKit reopened | 75 | 997 | 651 | 1707 | 1826 |
| Chromium fresh | 133 | 1001 | 589 | 1700 | 1854 |
| Chromium reopened | 130 | 1007 | 528 | 1651 | 1796 |

Each visit used a fresh browser context. Reopening retained Work files only.
The clock excludes browser launch, the native window and model loading. The
browser response events in the ledger measure headers. A separate Resource
Timing check measured the three concurrent plugin responses through the last
body byte. For one fresh/reopened pair the spans were 40/41 ms in WebKit and
55/56 ms in Chromium, with 7,750,397 decoded bytes per visit. These spans
exclude script evaluation. The small samples do not establish a general
browser ranking, a paint cost or a signed-app launch time.

### Isolating the Work process

A separate three-pair WebKit run with `EVONWORK_TRACE_STARTUP=1` on the
instrumented development host recorded cumulative microseconds to stderr.
The trace contains only fixed stage names and elapsed time. The second host
digest and raw values are in the same ledger under `traced_webkit`.

| Median stage duration (ms) | Fresh | Reopened |
| --- | ---: | ---: |
| Work task start through child spawn | 3.6 | 1.9 |
| Child spawn to Harness login URL | 931.0 | 922.6 |
| Loopback authentication | 58.2 | 58.4 |
| Persist selection and become ready | 0.6 | 0.6 |

The Work frame cannot start loading until login completes. Profile Harness
bootstrap and defer independent panel work before changing the renderer.
Keep workspace validation, session isolation and authentication on every
open. This test did not measure model time to first token.

Run `make rust-work-dev DEV_APP=/path/to/developer/EvonWork.app` to stage
a separate ad hoc development app. Launch its resource host with the trace
variable set for a diagnostic. Run `make rust-work-test EVONINFER_BOT_RUNTIME=/path/to/harness/evonbot`
to include the packaged Work process test. The development target excludes
Office extensions and does not replace the production build.
