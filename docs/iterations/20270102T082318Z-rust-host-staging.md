# Stage the Rust host for the native window

## Prior result

The [Responses iteration](20270102T080717Z-responses-json.md) left the
native build on a separate Python path. On d96f8ed the first mapping
assertion failed. Tauri expected a frozen host and a client-runtime
directory even though the isolated Rust developer target worked. No
old installer was built or tested.

## First principles

Supported — The process the window actually launches must work without
a Python interpreter. Compile the core with its locked Cargo graph,
check the embedded Work and Server assets, storage, datasets, memory
and package catalog under an empty PATH, then replace the resource.
Compare its digest with the app copy before Developer ID signing can
alter Mach-O bytes. Retain the full self-test with the external worker
and manifest. The preflight alone cannot establish a working app.

## Occam

Supported — Keep the existing Tauri entry path, window, Node Harness,
WebKit and build driver. Ship one client executable at that path.
Remove the frozen Python gateway and its bundler instead of maintaining
two launchers. Reuse the existing endpoint environment variable for the
capture helper. Collect both locked Cargo dependency graphs by package
ID. Retain the separate Office and CLI tree pending further work.

## Pareto

Partial — This fixes the path used to assemble every new client and a
repeatable failure before a release capture can open. It takes priority
over more output formats. The frequency of user-visible failures and
effect on 16 GiB hardware have not been measured.

## Decision rule

See ew-host-plan. Compare the Rust output, Tauri resource and application
host directly. Reject missing, modified, linked, non-executable and stale
copies. A failed check must preserve the previous staged file. Require
offline checks, login on the disposable listener and clean exit. Stop
on incorrect asset mapping, dependency on a Python host, missing notices
or loss of engine verification. Exclude signing for distribution, real
inference and performance measurements.

## Results

Apple M2 Max, 96 GiB. Built a development Tauri application from the
current native source with locked, offline Cargo inputs. The 10,698,048
byte arm64 host matched across Cargo output, resource staging, Tauri
app and the ad hoc test copy. The linked libraries listed by otool
were libiconv and libSystem. The core check passed under network denial
and an empty PATH. The full release-profile self-test correctly failed
in the absence of the LTS files. After copying only Harness and the LTS
libexec tree from a development bundle, the ad hoc app passed strict
signature verification and the offline full self-test. No Python sources,
bytecode, libpython or client-runtime were found in those resources.

The desktop capture helper still supplied an unsupported API URL flag.
The staged host exited before emitting a ticket. Using the existing
environment option instead, both the staged binary and the app copy
accepted one login, rejected ticket replay, delivered exactly one
authenticated diagnostic to the intended loopback fixture despite a
conflicting inherited endpoint and removed the private launch file.

The independent Cargo inventories covered 167 core and 238 window
packages with overlap. All indexed notice files existed. The build
lock dropped seven packages. The final packaging, signing helper and
Office fixture run passed 27 tests. The two earlier selections passed
18 and 26 tests while adding cases. Do not pool these runs.

Rust checks passed 42 unit, nine console and two native tests. The
ignored packaged Harness case passed separately. All-feature Clippy
and the changed Python source checks passed. The actual staged host
passed 11 WebKit cases. Reviewed the reopened profile and final
Responses screenshots against the saved single-slot 32,768-token
profile and the fixture's six times seven result.

## Failures and limits

The initial mapping check failed and stopped on its first case.
The obsolete capture option caused the separate launch failure above.
The missing LTS failure was an intentional negative control. The
development native build warned about the unused preferences argument
without Sparkle. No distribution signing, user desktop launch, release
DMG, real model, 16 GiB qualification, performance or cost study.
The dev copy excluded Office and the legacy CLI. The regular local-engine
tree still packages Python. These checks give no installer size or
startup improvement estimate.

## Decision

Keep — Use the checked Rust host for native staging. Hold distribution
until the remaining core runtime and acceptance work is complete.
Reject mismatched bytes or failed self-checks without falling back to
the old host.

## Next test

The packaged serve command used in scripts/measure_release_site.py
still invokes the Python launcher. Exercise its required loopback,
port, credential and weight options against an isolated Rust test
worker. Require correct authentication, cancellation, shutdown and
rejection of unsupported flags before replacing that path. Keep
Office and generated Python separate. Do not start real inference.

## Evidence

Source `47518b8d47770af7970945b72d6716a7d9f19c5a`

Development host SHA-256 `3964b4b41975b70c6e7ef7419c3e3684e651ba9ffbd42e6c3d5dcd7aec549200`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-host-before | `9194582c218841b7db86e2164608856b7e5ee63a3a68681d0e75599485755b23` | No test totals |
| ew-host-bundle | `e4cc8d6045fc46f6b92e67b06f71c59030bab12ca2f003b8fd9da174380a9a11` | No test totals |
| ew-host-bundle-login | `26d558f654f1afd7a0da885c9cd9775c95ed1a1c928e3bcde0763d7edb48e057` | No test totals |
| ew-host-capture | `26d558f654f1afd7a0da885c9cd9775c95ed1a1c928e3bcde0763d7edb48e057` | No test totals |
| ew-host-capture-before | `644de1ebf4ddebd66f5b8cbb0a33362bb43424ca1ad5bbfac2d7ca0b2b935123` | No test totals |
| ew-host-clippy | `aab1dbd69ddebdd3bd92a033178a8001f322bfe3102451028742c0f4f17964a7` | No test totals |
| ew-host-full | `b16e5a700e91fe3c9c2bf359328661995ba3d01e807098f4cf26b6d3aed91182` | 42 pass, 0 fail, 0 ignored, 0 measured, 0 filtered / 9 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 9 filtered |
| ew-host-helpers | `0616d6aa11496391686dcbd658123e51d8d057e1f02661af7ef8512554e404d8` | No test totals |
| ew-host-licenses | `d70ce45bc1f6bad932e4064265750db7a16d5612bb4b34996dbe0f97e84d5e96` | No test totals |
| ew-host-lint | `82b3e6a6c090a57601d22943bd23fca9218d1031dbe5a7b754092f9a156b4f18` | No test totals |
| ew-host-lint2 | `b983d5b889252b115485f6bfe534492d8fa03ab0dbb60818cb3687ec50196a2b` | No test totals |
| ew-host-lint3 | `88f5b6418483fde5b6eeb2096dc8a9567efa1b851b26f64f1ca4046b44810924` | No test totals |
| ew-host-lock | `b495127ef8c92e5a0a2178d1c71781ddd1f19f66bc614a2403d22eb0cf1a79ca` | No test totals |
| ew-host-native | `ed1abbce29c735715165f8fd6ebbf597a44a45c4bf410fe53d4b1e09489b7828` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-host-packaging | `e23f44c2d13e8da0b30b78b1310614232400b857ed704331a0e56a0e94735d62` | No test totals |
| ew-host-packaging.xml | `a86d136a6a0ac08b1d5d72609f270b6f8a26f2bb2e2dfd9c83b838a8a2083a22` | No test totals |
| ew-host-packaging2 | `6b07b5e878b6a15e9b8af1aaf75d4afa7c28a8c12dbb1f5282b285be5f8cdd59` | No test totals |
| ew-host-packaging2.xml | `dc049af9baf3689150f4aa75f2610adefdfba9d2e5d385359deade7acb5df897` | No test totals |
| ew-host-plan | `2d4dbac1d970e665a6395648c845056af21fdbd400b4b41dfa94f4249596d5b7` | No test totals |
| ew-host-screens | `361b91c309ff9f2a887572722337dc6de2382368ab07c70dc51b96c9a1c454d7` | No test totals |
| ew-host-stage | `36848e906d1bbb2522d4b9d2292f013941de268d9fa69a64c2b1941afbc30c92` | No test totals |
| ew-host-tauri | `7c5d37607af7555c6d672ada8b9f9e789e76e9522e576aa3ec378bba3b7ac23d` | No test totals |
| ew-host-webkit | `6900feb663ef8d14888c82c0015656006944168caa99e31ffb523cb15d6e677c` | 11/11 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
