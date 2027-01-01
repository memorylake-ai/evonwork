# EvonWork Rust host

This development target runs the existing macOS window, WebKit and packaged
Node Harness. Rust owns the console, session and gateway processes. The
development bundle excludes the production Python runtime and Office extensions.
It cannot replace a signed release.

## Local checks

Use an existing developer bundle containing the reviewed local engine and
Harness. Run these commands at the repository root.

```sh
make rust-work-test EVONINFER_BOT_RUNTIME="$DEV_APP/Contents/Resources/harness/evonbot"
make rust-work-dev DEV_APP="$DEV_APP"
```

The last line gives the path to a new ad hoc app. Set RUST_APP to that path.
For the independent browser checks use Node 22.13 or later and a local
playwright-core installation with matching WebKit. PLAYWRIGHT_CORE may point
to its index.mjs if the package is outside the Node module search path.

```sh
make rust-work-webkit RUST_APP="$RUST_APP"
```

Each browser test uses the staged host with an empty PATH, a temporary home
and a private loopback endpoint. The Server case stalls HTTP, creates a
profile without downloading files, reopens the host and edits and deletes the
same record. The Work case types two messages into the packaged editor,
checks the Standard system message and tool schemas, and inspects the second
request for the saved fact. The responses are fixtures. These tests measure
neither quality of generated answers nor model latency. See
[the startup diagnostic](RENDER-CHECK.md) for separate render and input checks.

## Release gaps

* A saved profile and an installation that passed startup verification have
  distinct states. Quick start requires a previously verified IQ1 configuration.
  Download and resume, initial verification, switching with rollback and the
  full setup report still need integration.
* The process test uses a separate reader fixture and tiny shards to check
  replacement detection, restart and child cleanup. Real engine startup,
  structured responses, diagnostics, evaluation and usage parity still need
  qualification. A loopback status timeout never qualifies a worker as ready.
* Production packaging, extension isolation and qualification on both Macs
  remain separate. Keep distribution disabled until the migration is complete.
