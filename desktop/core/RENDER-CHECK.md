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
