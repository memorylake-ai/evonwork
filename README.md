# EvonWork

[EvonWork for Mac](https://evonwork.vercel.app/) · [Agent benchmarks](https://evonwork.vercel.app/#agent-lab) · [Local AI on macOS](https://evonwork.vercel.app/#compare)

EvonWork is an open-source client for Apple silicon. **Work** runs EvonBot for conversations, tools and files. **Server** runs EvonInfer for local Qwen inference, shared API access, evaluations and request traces. Both workspaces are also available in the browser.

[EvonInfer engineering roadmap](project/agent-execution.md) · Designing an agent inference and execution system for Apple silicon, from the first tool decision to a verified result.

<!-- current Mac release -->
## EvonWork 0.10.2 for Mac

[Download the signed and notarized arm64 DMG](https://github.com/memorylake-ai/evonwork/releases/download/v0.10.2/EvonWork-0.10.2-arm64.dmg) · [Release notes and requirements](https://evonwork.vercel.app/blog/releases/v0.10.2/) · [Changelog](https://evonwork.vercel.app/changelog/)

Open **Work** and ask a question if your engine is connected. To run a model on this Mac, choose **Server → Profiles → Get started**, pick a task and select **Next**. Review the recommended model, memory budget and free disk space. [Choose a profile](docs/model-setup.md#evonwork-0102)

Choose **Save & download** to fetch missing files or **Save & start** when the weights already exist and the server is idle. EvonWork checks local files before use. The default library is `~/.evoninfer/models/snapshots/`. Use **Advanced setup** to select another location.

![Model setup in the signed EvonWork client](website/public/assets/releases/v0.10.2/setup.png)

Disk-backed IQ1_S and IQ2_XXS keep a 16K automatic window. The 32K readers are experimental and require confirmation. Eligible 64 GB and 96 GB Macs use Q4 with DFlash2 at 32K and 64K respectively. [Memory requirements and profile selection](docs/mac-startup.md)

**New in 0.10.2** · After **Restart engine**, open the running profile in Server and choose another ready profile. **Cancel** keeps the current session running. **Stop and switch** waits for active requests to finish. [See the signed restart and switch check](website/public/assets/releases/v0.10.2/handoff.json).

Local tuning now separates stock IQ1 from MemoryLake-Agent-IQ1. If older runs lack a weight identity, run the evaluation twice on each configuration to build a fresh comparison. Automatic 32K selection counts results for the reader your Mac actually used.

![Only the verified profile appears in the signed client’s startup menu](website/public/assets/releases/v0.10.2/ready.png)

Keep working while you prepare another profile. Choose **New profile → Change model or weights** to try **MemoryLake-Agent-IQ1**. Watch individual files in Downloads and switch manually after verification. Removing a profile keeps its weights. [Profile behavior and recovery](docs/profile-design-review.md)

**Upgrading from 0.9 or earlier?** Create a profile again. The private Work browser starts with **All websites** even if you restricted access before. For individual approvals, choose **Work permissions → Ask first** before using the browser. [Upgrade checks](website/public/assets/releases/v0.10.2/profiles.json)

Open **Software Update Settings… → What’s New…** to read the highlights offline. Notifications can be muted independently of automatic checks.

Open **Server → Diagnostics → Self-check** to review your Mac, run a preflight or verify streaming and agent tools on the current engine. Inspect the last ten reports and preview a local JSON export. A live check leaves file integrity marked as skipped. [Understand the checks and calibrate a profile](docs/adaptive-inference.md)

![Self-check showing live results and checks outside the scope of a running endpoint](website/public/assets/releases/v0.10.2/selfcheck.png)

**Server → Profiles** recommends a Qwen4-35B-A3B profile using the detected chip, installed memory and available readers. On a Mac with **16 GB total**, the IQ1_S profile allows **12 GiB for the engine**, leaves **4 GiB for macOS and other apps**, and needs **19.81 GiB of original weight files on SSD**. The [installer check](website/public/releases/v0.10.2.json) uses this cap on a 96 GiB M2 Max. Physical 16 GB performance remains unverified. [Compare profiles](https://evonwork.vercel.app/#mac-matrix)

Click the server icon in the macOS menu bar to start or stop local inference, check active requests and see today's usage by key (UTC). To keep serving after quitting the client, enable **Server → Settings → Engine → Run Server in the background**, save and start the engine.

Choose **Agent throughput** in Advanced setup with Q4 and DFlash2 to verify draft proposals on the first file edit. With recording enabled, **Server → Request traces → Live** shows active requests and recent token sources. [Signed first-edit checks](website/public/assets/releases/v0.10.2/edit-routing.json)

| Browser use · approved form | Computer use · permission guidance |
| --- | --- |
| ![EvonBot returns a unique form receipt](website/public/assets/releases/v0.10.2/browser.png) | ![Computer use shows Mac access controls](website/public/assets/releases/v0.10.2/computer-use.png) |

We tested 8K Workspace essentials and 64K Standard separately. In the [first Standard attempt](website/public/assets/releases/v0.10.2/browser-first-attempt.json), the form received one valid submission but the agent returned tool markup instead of the receipt. In the completed check, both presets submitted once and returned the correct receipt. With **Ask first** enabled, the sites saw zero requests before approval or after revocation and refusal. The Computer use check recorded the refusal of a Calculator request. The [signed Work checks](website/public/assets/releases/v0.10.2/capture.json) cover Mac permission guidance and refusal only.

![Work showing a completed EvonBot file read](website/public/assets/releases/v0.10.2/work.png)

| Server controls after an engine restart | Usage by API key |
| --- | --- |
| ![Server overview and restart control](website/public/assets/releases/v0.10.2/server.png) | ![Requests and tokens for two application keys](website/public/assets/releases/v0.10.2/usage.png) |

These captures come from the WebKit console bundled in the signed disk image. [Model setup](website/public/assets/releases/v0.10.2/setup.png) and [Settings](website/public/assets/releases/v0.10.2/settings.png) show the signed Mac layout at 1280 CSS pixels. See a [completed browser form](website/public/assets/releases/v0.10.2/browser.png) and the [native Mac permissions](website/public/assets/releases/v0.10.2/computer-use.png). [Signed gallery and checks](website/public/assets/releases/v0.10.2/capture.json)
<!-- end current Mac release -->

## Quick start

When upgrading from 0.9 or earlier, create a profile again to reuse downloaded weights.
The private browser defaults to **All websites** on a fresh setup.
Choose **Work permissions → Ask first** to review each site or disable Browser use for offline tasks.
See [Work permissions](docs/operator-guide.md#work-in-evonbot) for Mac access and signed-in tabs.

Download the signed installer from the [Mac download page](https://evonwork.vercel.app/#start) for Apple silicon on macOS 15 or later. Open it and drag **EvonWork** into Applications. The app includes EvonBot, EvonInfer and their runtimes. Model setup can download the selected weights or reuse a local copy.

To run the web client from source, install [uv](https://docs.astral.sh/uv/) and use a source checkout.

```sh
git clone https://github.com/memorylake-ai/evonwork.git
cd evonwork
uv run --locked --no-dev --extra bot evoninfer console
```

On first launch, choose **Server → Profiles** to start local inference, or **Server → Connection** to connect an existing endpoint. Then open **Work** and send a message. Use the folder control in a new chat to choose a project when you want EvonBot to work on files. The macOS app includes the Harness runtime. [Desktop build guide](docs/development.md#desktop-distribution) · [EvonBot guide](docs/operator-guide.md#work-in-evonbot)

Existing installations can keep using the `nanoagent` command and their existing local library. Fresh installations use `evoninfer` and store private state in `~/.evoninfer`. [Upgrade and compatibility](docs/development.md#upgrading-an-earlier-local-build)

## Mac requirements

| What you want to run | Mac requirements |
| --- | --- |
| Playground and EvonWork connected to another inference server | The signed download requires Apple silicon and macOS 15 or later. In remote-server mode the client loads no local model weights. |
| Bundled EvonBot runtime | The upstream Apple silicon wheel targets macOS 14+. The integration is exercised on the reference M2 Max and can use a separately hosted inference endpoint. |
| Qwen4-35B-A3B with 16 GB total unified memory | The IQ1_S CPU reader maps two local weight files from SSD. Setup reserves at least 4 GiB for the rest of the Mac. The qualification record identifies the Mac used, context length, engine peak and tool verdict. |
| Qwen4-35B-A3B 4-bit with DFlash2 | The signed client includes the arm64 Metal worker. Published reference runs use a 38-core M2 Max with 96 GiB unified memory on macOS 26.6.2. |
| Experimental model-specific Metal build | Available from source for that exact M2 Max configuration. Each compiled archive is tied to its macOS build and pinned checkpoints. |

The Q4 target and DFlash2 draft together use **30.68 GiB of storage**. A Q4 reference evaluation reached **61.08 GiB** of accounted engine memory. Work can also connect to a separate engine. [Compatibility and memory sizing](docs/compatibility.md)

To compare precisions of the same Qwen4-35B-A3B on a prospective Mac, run `uv run --locked evoninfer models precisions --ram-gib 32` from the source checkout. The offline planner shows each variant's pinned weight-file size, the space those files leave under the chosen memory budget and its qualification status. [Precision and hardware design](docs/qwen4-precision.md)

## Open EvonWork

The mode switch remembers your choice. Open **EvonInfer → Playground** to resume the current API conversation. Replies stream into the transcript. **New session** clears it. Choose **Agent tool → Send request → Return fixture result** for a two-turn conversation. **API debug** lets you edit the exact Chat Completions or Responses request, copy a cURL command and inspect JSON or streaming events. Select **Trace** to see the recorded execution phases for that call. [Playground guide](docs/operator-guide.md#use-the-playground)

**Desktop.** Follow the [desktop build guide](docs/development.md#desktop-distribution) to create the arm64 disk image in `dist/`. Open the image, drag **EvonWork** to Applications and launch it. Choose **Model setup** to compare the 12 pinned Qwen4 representations and review download bytes and disk space. The app includes the native worker, an isolated Python interpreter and all inference dependencies. An installation with local weights can start offline. [Model setup guide](docs/model-setup.md)

If you already run a compatible server, open **Connection**, enter its `/v1` base URL and key, then select **Test & connect**. A local developer build uses an ad-hoc signature. The downloadable DMG uses a Developer ID signature and a stapled Apple notarization ticket.

**First evaluation.** In **Datasets → Agent work orders → Run evaluation**, leave the case limit at one. Open the result to inspect the tool and receipt verdict. In **Request traces**, enable recording before a run to inspect its individual API calls.

**Settings.** Press **⌘,** in the desktop client or select **Settings** in the sidebar. **Memory & cache** controls the total engine budget, Metal buffers, hot and disk prefix caches, the first checkpoint and idle unloading. **Access** connects another endpoint, copies the local key or changes it. **Request traces → Swimlanes** opens the request timeline. [Operator guide](docs/operator-guide.md)

## Serve a model on this Mac

**Packaged arm64 engine.** Build the archive with `make engine-package` on Apple silicon. Extract `evoninfer-engine-0.2.1-macos-arm64.tar.gz` into a writable folder. Install [uv](https://docs.astral.sh/uv/) and run the following from that folder. First launch installs the locked Python dependencies. The archive includes the native engine and scheduler. [Engine installation and first evaluation](docs/engine-quickstart.md)

```sh
./evoninfer models fetch
./evoninfer serve
```

**Build from source.** Install the pinned native toolchain, then run these commands from the checkout. The target and draft require tens of gigabytes of local storage. Existing checkpoint directories can be supplied through `NANO_TARGET_DIR` and `NANO_DRAFT_DIR`. [Toolchain and build guide](docs/development.md)

```sh
make setup
make native
uv run --locked --extra inference evoninfer models fetch
uv run --locked --extra inference evoninfer serve
```

Model downloads resume when you run the same fetch command again. Use `evoninfer models fetch --workers 8` or choose **Download connections** in the setup wizard to adjust parallel transfers. [Model setup](docs/model-setup.md#run-and-resume)

The default API base URL is `http://127.0.0.1:18767/v1`. Each operator gets a private API key. The local EvonWork discovers the last endpoint started with the same state directory. To use another port, pass `--port` to `serve`. Run `evoninfer doctor` for setup diagnostics and `evoninfer selftest` to verify bundled fixtures.

Agents that repeatedly send a shared tool catalog can start the engine with `evoninfer serve --prefix-first-tokens 1024`. The first 1,024 tokens must match within the same caller scope. EvonWork shows restored tokens and prefill time for each recorded request. [Cache settings](docs/development.md#configuration)

## Use an API or agent harness

```python
import os
from openai import OpenAI

client = OpenAI(
    base_url="http://127.0.0.1:18767/v1",
    api_key=os.environ["EVONINFER_API_KEY"],
)
result = client.responses.create(
    model="qwen4-35b-a3b",
    input="What is six times seven?",
    reasoning={"effort": "none"},
    store=False,
)
print(result.output_text)
```

```sh
export EVONINFER_API_KEY="$(uv run --locked evoninfer key)"
uv run --locked evoninfer pi -- --thinking off --print "List the files in this directory."
```

See the [API and compatibility reference](docs/api.md) for authentication, streaming, tool history, backpressure and request tracing. The [evaluation guide](docs/evaluation.md) describes the bundled GSM8K, agent, code and long-horizon suites.

## Project and evidence

| What you need | Where to look |
| --- | --- |
| Product, users, workflows, release readiness | [Product report](docs/product-report.md) |
| Architecture, memory, experiments and limitations | [Technical report](docs/technical-report.md) |
| Compile the pinned Qwen4/DFlash2 workload for the 38-core M2 Max | [Model-specific Metal build](docs/qwen4-m2max.md) |
| Requirements, issue queue, milestones and acceptance criteria | [Project board](project/STATUS.md) |
| System boundaries and design decisions | [Architecture](docs/architecture.md) |
| Build, test, package and reproduce results | [Development guide](docs/development.md) |
| Security model and private reporting | [Security policy](SECURITY.md) |
| Contribution and review workflow | [Contributing](CONTRIBUTING.md) · [Community conduct](CODE_OF_CONDUCT.md) · [Changelog](CHANGELOG.md) |

Original project code uses Apache-2.0. Vendored sources, datasets and the typeface retain their respective licenses. Model weights are downloaded separately. [License](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
