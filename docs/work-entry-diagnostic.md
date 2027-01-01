# Work entry diagnostic, 1 January 2027 UTC

This is an offline client diagnostic on M2 Max, not an inference measurement or
installer qualification. Keep Build 32 (aeb035b) rejected. Use its distribution
host, matching staged web runtime, a disposable blank home with updates off,
headless WebKit at 1440 × 950 and a loopback fixture for the model list,
diagnostics (32K, 4096) and empty traces. Never send a completion. Measure
monotonic times from navigation through start, configuration write, authenticated
gateway readiness, frame response and visible editable composer. Keep errors,
time to host launch, new and repeated home measurements separate. Do not store
login URLs, credentials, user messages or full paths.

Compare the current 550 ms UI polling with bounded readiness notification on
the source host using the same runtime, fixture and renderer. Run a fresh
profile and two reopens per variant. Require a smaller median delay from
gateway readiness to the first frame, no new failures or stale mounts and
no regression above 20% in median navigation to editable composer. Check
authorization, timeout, disconnection and relaunch paths separately. If
profiling identifies a different dominant delay, record it separately.
