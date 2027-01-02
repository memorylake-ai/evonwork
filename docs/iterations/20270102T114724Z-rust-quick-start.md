# Start the reviewed profile in the selected background mode

## Prior result

The [background preference](20270102T112805Z-rust-login-settings.md)
persisted across console opens. The test had to create a job between
clicks. Its next question was whether Quick Start actually used that
preference. On 6a2c3b9 a reviewed fixture called the foreground preparation
hook once and made zero registrations. The hook rejected the call and
the expected zero-call assertion failed.

## First principles

Supported — The user expects the selected service to be usable when
Start reports success. A registered job can still be checking its
weights. Block that check independently and verify the absence of a
ready response. On success, compare the runtime with the authenticated
gateway. On cancellation, check the job, child and listener.

## Occam

Supported — Reuse the registration lock, profile checks and private
control socket. A read-only probe leaves request admission open.
It checks the peer, runtime, owner and live reader. A PID alone would
also identify the waiting fixture. A second daemon would require its
own lifecycle and add work on a 16 GiB Mac. The probe runs only during
startup. A failed check cannot trigger a second foreground reader.

## Pareto

Partial — Ignoring a saved preference affects the entire background
startup path and could leave the user without service after quitting.
The first broken step was reproducible with a single request. Fix that
before tuning launch time. Real frequency, memory savings and impact
on retention are unknown.

## Decision rule

For one reviewed local profile require one registration, zero foreground
preparations and a matching runtime after readiness. Refuse duplicate,
unreviewed, stale-owner and occupied-port launches without registering
a job. Never send credentials to an unknown listener. Protect queued
work. Allow a verified Disable during verification with no surviving
reader. After the first trial also require an explicit cancellation
receipt following confirmed removal. Reverse the change on premature
readiness, unauthorized control, a second reader or lost cancellation.

## Results

One M2 Max with 96 GiB, private test homes, simulated login commands,
fixture shards and a substitute reader. The revised probe observed zero
foreground preparations and one registration. The runtime matched
the authenticated service summary. Repeating Start returned 409 with
the count unchanged. Missing review requested review, a changed owner
key returned 403 and an occupied port returned 409. Those three attempts
created no job file and issued zero registrations. The competing
listener accepted zero connections in the 80 ms observation window.

With verification held, Start was still pending and another Start
returned 409. Disabling this generation led to one registration and
one unload. The original request returned 200 with cancelled set,
no late child marker appeared and the port was released.

Each WebKit window at 1300 by 840 used the same private home. The
fixture supplied a reviewed profile after enabling the preference
and opened the simulated reader only after observing registration.

| Action | HTTP | Stored and visible switch | Registrations | Unloads |
| --- | --- | --- | --- | --- |
| Enable | 200 | On | 0 | 0 |
| Start | 200 | On | 1 | 0 |
| Disable with a queued request | 409 | On | 1 | 0 |
| Disable after the queue drained | 200 | Off | 1 | 1 |

Each click issued one POST. A fresh status read agreed with the
database and job file. The Start receipt matched the separate local
server read. The last click closed the port.

I reviewed the four final captures against those records. They show
offline with the switch on, online with the ready notice, online with
the active-request warning and finally offline with the switch off.
The profile review changed the context from 65536 to 32768. The header
has no background Stop control yet. The cancellation result during
verification was checked at the API only.

The shared UI run passed 127 cases with no skips or errors. Rust passed
75 unit and 10 console cases. Both ignored cases ran separately and
passed, one Harness reconnect and one WebKit login test. The development
app passed 13 WebKit cases and two native tests. The Work capture shows
two fixture replies and the memory sidebar entry. The two request records
show saved counts 0 and 1 with the same 40 tools. A save notification
remains visually unverified.

The Cargo host digest matched the staged host and both development
bundle copies. The isolated ad hoc copy passed strict signature checks
and offline self-tests with the provisioned v0.1.41-lts resources,
an empty PATH and no Python runtime in the resources. All five
distribution-disabled service commands refused execution in that copy.

## Failures and limits

The first cancellation trial left no child but returned 409. The
client would show an incident. The revised controller checks for a
committed Disable and confirmed job removal under the service lock.
An early compile warned about an unused test route before the console
cases were added. Keep the failed baseline, five-case trial, focused
19-case run and browser reruns separate. They overlap.

Cancellation before an identifiable control socket exists remains
restricted. No real login item, reboot, hung job, model response,
16 GiB hardware, production signature or installer was exercised.
The controller is injected in a test console only. Startup latency,
memory, swap and energy are unmeasured. This does not qualify a release.

## Decision

Keep — Retain the route behind the controller gate. Leave distribution
disabled until installed lifecycle coverage includes Setup, Stop,
Restart and recovery.

## Next test

Start a reviewed background profile and try Stop from the console.
Require a matching idle runtime, one unload, a released port and the
preference still on after reopening. Check the screenshot, service
and database. A queued request, stale runtime, duplicate Stop or
foreign listener must cause no additional unload. If any check fails,
keep the control unavailable and repair the ownership check first.

## Evidence

Source `9f4e0d8605c04a8046d75fbbbd92c9c676a02fdc`

Development host SHA-256 `2cb636208c197f47fd84458b9d78618c7ccc8e8cb157c2515719fc38d5aba456`

| Local log | SHA-256 | Test totals in run order |
| --- | --- | --- |
| ew-quick-before | `07ece10775444e8570b7b2a698f665fee362f00062d7122f9d98f65c970a4b10` | 0 pass, 1 fail, 0 ignored, 0 measured, 73 filtered |
| ew-quick-bundle | `f9de9d6a2aadeced17dab71186f3a6882deee670a9b14bfb53d2fecb4afdd31c` | No test totals |
| ew-quick-check | `51c8ab984bf96b8e618121d084f236ebd02ec8cb3fae4d9440b9c7c0a5de1569` | No test totals |
| ew-quick-clippy | `a41051563a4cb5fc1b1bcdd9aa0ba28ca80f7736d629d90cc138218756e8e3a9` | No test totals |
| ew-quick-first | `a11f64914aefa9a8d56c587b19bee082ce0604e832fe3cd8ccefae0f38b39afa` | 5 pass, 0 fail, 0 ignored, 0 measured, 71 filtered |
| ew-quick-full | `364a51454f746f34fce63340726d5b81c8ccd30dd9617f031e2ee600f2c720ca` | 75 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 10 pass, 0 fail, 1 ignored, 0 measured, 0 filtered / 1 pass, 0 fail, 0 ignored, 0 measured, 10 filtered |
| ew-quick-layout | `d53c0998b1d0841928d681ea308684043ab5d5023741d7c257d35cf7b2dddee6` | No test totals |
| ew-quick-lint1 | `e75b579cd6d88daee139b7b3202b87cf637592acbae4137ff7ad9353657d2c96` | No test totals |
| ew-quick-native | `deea0ba9f189dd276487d0f4fc2ae1adca6cfb77db00e1bae4861a513ff7c1e2` | 2 pass, 0 fail, 0 ignored, 0 measured, 0 filtered |
| ew-quick-plan | `4d9601b864434ead88a1ba19a2f4a4dbf74f41b7754bee8b062df8dccbf24171` | No test totals |
| ew-quick-screens | `3b90d2dca6f211d069054301f4698057a6bc8f70605c93adadf7509205de58c7` | No test totals |
| ew-quick-target | `a569e05908e6d09e79b4250c5b0721d7b0df7cf57159211f1b098a7e6f4b67fa` | 19 pass, 0 fail, 1 ignored, 0 measured, 56 filtered |
| ew-quick-tauri | `65382771515e6a4f039d7b02174e0e3044da5c2fa40e02dc811ebd003489ccd8` | No test totals |
| ew-quick-ttft | `655e96b7ac58db8752d5560d0475a957f6fe4ea37c151885c101a67bdce044bd` | No test totals |
| ew-quick-ui1 | `65b65a56c7ad93b345f3294cc90127939d9cf4c1a483e45bead981372b73d99a` | 1 pass, 0 fail, 0 ignored, 0 measured, 75 filtered |
| ew-quick-webkit | `d8c44eb26cb34d7d20d2429c479997af52fdb66f515f9124806426f60218c063` | 1 pass, 0 fail, 0 ignored, 0 measured, 75 filtered / 13/13 pass, 0 fail, 0 cancelled, 0 skipped, 0 todo |
