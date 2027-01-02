"""Capture the signed Work and Server interfaces and exercise their live controls."""

import argparse
import hashlib
import json
import os
import plistlib
import re
import secrets
import socket
import struct
import subprocess
import tempfile
import time
from contextlib import ExitStack, contextmanager
from pathlib import Path
from urllib.parse import urlsplit

import ui_audit
import ui_gate
import work_audit
from check_work_automation import (
    browser_dialog,
    check_native_denial,
    check_revocation,
    native_dialog,
    native_events,
    native_panel,
    native_permissions,
)
from console_layout import (
    REPORTED_SETUP_WIDTH,
    check_settings,
    check_setup,
    check_unchecked_setup,
    settings_surface,
    setup_geometry,
)
from measure_release_site import mounted, serving, utc
from playwright.sync_api import expect, sync_playwright
from release_qualification import sha256, version
from release_surfaces import check_work_latency, layout_roles
from verify_bot import check_conversation

from evoninfer import keys, paged_model, preferences
from evoninfer.connection import Connection
from evoninfer.engine import lts
from evoninfer.store import Store


@contextmanager
def console(engine, home, connection, *, entry=None):
    """Launch the sealed app's console sidecar with a disposable local workspace."""
    url, key = connection.credentials()
    if entry is not None:
        # The disposable API listens on a random port. Treat it as the
        # local model just like a running installed profile.
        state = home / ".evoninfer"
        state.mkdir(mode=0o700, exist_ok=True)
        Store(state / "workspace.sqlite3").set("local_endpoint", url)
    env = dict(
        os.environ,
        HOME=str(home),
        EVONINFER_HOME=str(home / ".evoninfer"),
        EVONINFER_API_URL=url,
        EVONINFER_API_KEY=key,
        HF_HUB_OFFLINE="1",
    )
    with (home / "console.log").open("a") as log:
        host_start = time.monotonic()
        proc = subprocess.Popen(
            [
                engine.parent / "evoninfer-client-host",
                "console",
                "--port",
                "0",
                "--desktop",
            ],
            stdout=subprocess.PIPE,
            stderr=log,
            text=True,
            env=env,
        )
        try:
            ticket = json.loads(proc.stdout.readline())["launch_url"]
            if entry is not None:
                entry["host_to_ticket_s"] = time.monotonic() - host_start
                entry["_start"] = host_start
            yield ticket
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=20)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def native_work_entry(engine, home, connection, report):
    """Time an actual app launch and repeat without submitting any model input."""
    if not ui_gate.desktop_available():
        return {"status": "desktop-pending"}
    home.mkdir(mode=0o700)
    app = (engine.parents[1] / "MacOS/evoninfer-desktop").resolve(strict=True)
    observer = home / "entry-observer"
    subprocess.run(
        [
            "xcrun",
            "swiftc",
            Path(__file__).with_name("work_entry.swift"),
            "-o",
            observer,
        ],
        check=True,
    )
    url, key = connection.credentials()
    state = home / ".evoninfer"
    state.mkdir(mode=0o700)
    store = Store(state / "workspace.sqlite3")
    store.set("local_endpoint", url)
    store.set("workspace_guide_seen", True)
    store.set("engine_lts_auto", False)
    env = dict(
        HOME=str(home),
        CFFIXED_USER_HOME=str(home),
        EVONINFER_HOME=str(state),
        EVONINFER_API_KEY=key,
        TMPDIR=str(home),
        USER=os.environ["USER"],
        LANG="en_US.UTF-8",
        HF_HUB_OFFLINE="1",
        PATH="/usr/bin:/bin:/usr/sbin:/sbin",
    )
    observations = {}
    for phase in ("fresh_s", "reopen_s"):
        if not ui_gate.desktop_available():
            observations["status"] = "desktop-pending"
            break
        if not connection.request("/v1/models", timeout=5).get("data"):
            raise ValueError("The model must already be running")
        start = time.monotonic()
        with subprocess.Popen(
            [
                app,
                "-SUEnableAutomaticChecks",
                "NO",
                "-SUAutomaticallyUpdate",
                "NO",
            ],
            env=env,
            cwd=home,
        ) as process:
            try:
                check = subprocess.run(
                    [observer, str(process.pid), app],
                    capture_output=True,
                    timeout=12,
                )
                if (
                    check.returncode
                    or check.stdout.strip() != b"editable"
                    or process.poll() is not None
                ):
                    observations[phase] = "input-unverified"
                else:
                    observations[phase] = time.monotonic() - start
            except subprocess.TimeoutExpired:
                observations[phase] = "observer-timeout"
            finally:
                report.write_text(json.dumps(observations, indent=2) + "\n")
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
    return observations


def save_outputs(turns, report):
    """Keep only timing and verification fields in the release evidence."""
    observations = [turn["output"] for turn in turns]
    report.write_text(json.dumps(observations, indent=2) + "\n")
    return observations


def queued_read(engine, home, connection, report):
    """Submit through the outer field on a separate cold host and fresh profile."""
    folder = home / ".evoninfer/work/workspace"
    folder.mkdir(parents=True, mode=0o700)
    (home / ".evoninfer").chmod(0o700)
    receipt = "EV-" + secrets.token_hex(8).upper()
    (folder / "release.txt").write_text(receipt + "\n")
    with sync_playwright() as pw:
        browser = pw.webkit.launch()
        page = browser.new_page(locale="en-US")
        with console(engine, home, connection, entry={}) as ticket:
            page.goto(ticket, wait_until="domcontentloaded")
            agent = page.frame_locator("#bot-client").frame_locator("iframe")
            turns, _ = check_conversation(
                agent,
                page.locator(".work-compose textarea"),
                "tools",
                receipt,
                events=lambda: native_events(home, engine.parent / "harness"),
                queued=True,
            )
            browser.close()
    return save_outputs(turns, report)


def wait_for_idle(connection, timeout=90):
    """Let trailing Work requests drain before testing a planned restart."""
    deadline = time.monotonic() + timeout
    idle_since = None
    while time.monotonic() < deadline:
        usage = connection.request("/nano/usage/1")
        if usage["generating"] or usage["queued"]:
            if idle_since is None:
                print(
                    "Waiting for active Work requests before restart.",
                    flush=True,
                )
            idle_since = None
        elif idle_since is None:
            idle_since = time.monotonic()
        elif time.monotonic() - idle_since >= 2:
            return
        time.sleep(0.5)
    raise ValueError("Work requests did not drain before restart")


def activate(button):
    """Verify the physical hit target and use the button's native keyboard action."""
    button.wait_for(state="visible")
    expect(button).to_be_enabled(timeout=45_000)
    button.scroll_into_view_if_needed()
    hit = button.evaluate("""element => {
        const box = element.getBoundingClientRect();
        const atCenter = element.ownerDocument.elementFromPoint(
            box.left + box.width / 2, box.top + box.height / 2
        );
        return element.contains(atCenter);
    }""")
    if not hit:
        raise ValueError(f"Another element covers the center of {button}")
    button.press("Enter")


def open_workspace(page, ticket, *, entry=None):
    """Time the mounted client separately from model startup and response latency."""
    page.set_default_timeout(45000)
    start = time.monotonic()

    def milestone(response):
        url = urlsplit(response.url)
        if response.status != 200 or url.netloc != urlsplit(ticket).netloc:
            return
        field = {
            "/api/bot/start": "navigation_to_start_ack_s",
            "/bot/frame": "navigation_to_frame_s",
        }.get(url.path)
        if field:
            entry.setdefault(field, time.monotonic() - start)

    if entry is not None:
        page.on("response", milestone)
    try:
        host_start = entry.pop("_start", start) if entry is not None else start
        page.goto(ticket, wait_until="domcontentloaded")
        if entry is not None:
            box = page.locator(".work-compose textarea")
            marker = secrets.token_hex(6)
            box.click(timeout=5000)
            box.press_sequentially(marker)
            expect(box).to_have_value(marker)
            expect(page.locator(".work-compose button.primary")).to_be_enabled()
            entry["host_to_input_s"] = time.monotonic() - host_start
            box.fill("")
            # Sample each animation frame. Assertion retries can add
            # hundreds of milliseconds after the temporary panel disappears.
            page.wait_for_function(
                "() => !document.querySelector('.work-compose')",
                polling="raf",
                timeout=45000,
            )
        agent = page.frame_locator("#bot-client").frame_locator("iframe")
        editor = agent.locator(
            '[data-composer-input][contenteditable="true"]'
        ).first
        editor.wait_for(state="visible")
        expect(editor).to_be_editable(timeout=45000)
        if entry is not None:
            entry["navigation_to_editable_s"] = time.monotonic() - start
            # Include the authenticated workspace and actual conversation
            # controls. A queued message in the outer field cannot pass this.
            for selector in (
                '[aria-label="Choose workspace"]',
                '[aria-label^="Access mode, current:"]',
                '[aria-label^="Select model, current "]',
                '[aria-label="Send message"]',
            ):
                control = agent.locator(selector).first
                expect(control).to_be_visible()
                if selector != '[aria-label="Send message"]':
                    expect(control).to_be_enabled()
            expect(editor).to_be_editable()
            entry["host_to_workspace_s"] = time.monotonic() - host_start
        return agent
    finally:
        if entry is not None:
            page.remove_listener("response", milestone)


def open_work_profile(
    stack, browser, engine, home, connection, *, report=None, **options
):
    """Measure a fresh host and a new host with the same profile and ready model."""
    results = {}

    def launch(owner, field):
        if report:
            if (home / ".evoninfer/work/active.json").exists():
                raise ValueError("A running workspace cannot qualify a launch")
            if not connection.request("/v1/models", timeout=5).get("data"):
                raise ValueError("The model must already be running")
        page = browser.new_page(**options)
        entry = results[field] = {}
        try:
            ticket = owner.enter_context(
                console(engine, home, connection, entry=entry)
            )
            return page, open_workspace(page, ticket, entry=entry)
        finally:
            if report:
                report.write_text(json.dumps(results, indent=2) + "\n")

    if report:
        with ExitStack() as first:
            page, _ = launch(first, "work_entry")
            page.close()
    page, agent = launch(stack, "work_reopen" if report else "work_entry")
    return page, agent, results


def check_selfcheck_export(page, home, store, connection):
    """Exercise the installed report view, then compare its export to local history."""
    activate(page.locator('#sidebar [data-page="reports"]'))
    previous = {row["id"] for row in store.setting("setup_selfchecks", [])}
    activate(page.get_by_role("button", name="Run live check"))
    panel = page.locator(".report-main")
    # Startup can already say "Live tests passed" on this engine. Wait for
    # the manual report before comparing its export with the newest receipt.
    expect(panel.locator(".report-label")).to_contain_text(
        "Live check ·", timeout=120_000
    )
    expect(panel).to_contain_text("Live tests passed", timeout=120_000)
    expect(panel).to_contain_text(
        "Verified on the current engine instance", timeout=15_000
    )
    with page.expect_download() as pending:
        page.get_by_role("button", name="Export JSON").click()
    path = home / "self-check.json"
    pending.value.save_as(path)
    raw = path.read_text()
    report = json.loads(raw)
    if report["mode"] != "verify" or report["id"] in previous:
        raise ValueError(
            "Expected a new manual live check after engine startup"
        )
    if report != store.setting("setup_selfchecks")[0] or any(
        value in raw
        for value in (
            connection.credentials()[1],
            str(home),
            str(Path.home()),
            "runtime_id",
        )
    ):
        raise ValueError(
            "The self-check export differed from history or exposed a local identifier"
        )
    return {
        "schema": report["schema"],
        "mode": report["mode"],
        "status": report["status"],
        "checks": {item["name"]: item["status"] for item in report["checks"]},
        "tool_requests": report["measurements"]["tool_requests"],
        "export_matches_history": True,
    }


def check_small_window(
    engine,
    home,
    target,
    folder,
    receipt,
    *,
    automation=None,
    click_report=None,
    entry_report=None,
    ordinary=True,
    all_websites=False,
    paged_library=None,
    chromium=None,
    turn_timeout_s=None,
):
    """Exercise ordinary Work with the 8K Metal or disk-backed local model."""
    home.mkdir()
    state = home / ".evoninfer"
    state.mkdir(mode=0o700)
    private = state / "work/workspace"
    private.mkdir(mode=0o700, parents=True)
    (private / "release.txt").write_bytes((folder / "release.txt").read_bytes())
    context = paged_model.MAX_CONTEXT if paged_library else 8192
    options = (
        "--context",
        str(context),
        "--max-tokens",
        "4096",
        "--slots",
        "1",
        "--no-draft",
    )
    options += ("--total-mib", "12288")
    with (
        serving(engine, target, home, options) as connection,
        sync_playwright() as pw,
        ExitStack() as stack,
    ):
        profile = connection.request("/nano/diagnostics")["engine_profile"]
        if (profile["context"], profile["max_tokens"], profile["dflash"]) != (
            context,
            4096,
            False,
        ):
            raise ValueError(
                "The signed engine did not start in the requested target-only profile"
            )
        connection.request("/nano/tracing", "PUT", {"enabled": True})
        browser = (
            pw.chromium.launch(executable_path=str(chromium))
            if chromium
            else pw.webkit.launch()
        )
        page, agent, entries = open_work_profile(
            stack,
            browser,
            engine,
            home,
            connection,
            report=entry_report,
            locale="en-US",
        )
        expect(
            agent.get_by_title("Choose the agent preset for your new task")
        ).to_have_text("Workspace essentials")
        turns, _ = check_conversation(
            agent,
            agent.locator("[contenteditable=true]").first,
            "small-window",
            receipt,
            turn_timeout_s=turn_timeout_s or (600 if paged_library else 180),
            events=(lambda: native_events(home, engine.parent / "harness"))
            if click_report
            else None,
        )
        features = {}
        if click_report:
            features["work_outputs"] = save_outputs(
                turns, click_report.with_name("small-window-output.json")
            )
        calls = [
            {
                key: row[key]
                for key in (
                    "status",
                    "input_tokens",
                    "output_tokens",
                    "finish",
                    "tool_count",
                    "error",
                )
                if key in row
            }
            for row in reversed(connection.request("/nano/traces")["items"])
            if row["route"] == "/v1/chat/completions"
        ]
        if paged_library:
            diagnostics = connection.request("/nano/diagnostics")
            memory = diagnostics["memory_guard"]
            if (
                memory["blocked"]
                or memory["limit_bytes"] != paged_model.MIN_BUDGET
                or not 0
                < memory["peak_resident_bytes"]
                <= memory["limit_bytes"]
                or profile.get("gguf_variant") != paged_model.VARIANT
                or not profile.get("disk_backed")
            ):
                raise ValueError(
                    "The signed Work session exceeded its disk-backed profile."
                )
            features.update(
                peak_resident_bytes=memory["peak_resident_bytes"],
                engine_limit_bytes=memory["limit_bytes"],
                turn_seconds=[turn["visible_after_s"] for turn in turns],
                kernel=profile["kernel"],
                work_renderer=browser.browser_type.name,
                renderer_version=browser.version,
                browser_reports_online=agent.locator("body").evaluate(
                    "() => navigator.onLine"
                ),
            )
        if automation is not None:
            agent.get_by_text("New Session", exact=True).first.click()
            page.set_viewport_size({"width": 1440, "height": 950})
            harness = engine.parent / "harness"
            subprocess.run(
                [
                    harness / "bin/node",
                    Path(__file__).with_name("check_work_browser.mjs"),
                    harness,
                    *(["--click-report", click_report] if click_report else []),
                    *([] if ordinary else ["--legacy"]),
                    *([] if all_websites else ["--ask-only"]),
                ],
                check=True,
                timeout=120,
            )
            features["work_browser"] = browser_dialog(
                agent,
                home=home,
                harness=harness,
                evidence=click_report.with_name("essentials.json")
                if click_report
                else None,
                ordinary=ordinary,
                page=page if all_websites else None,
            )
            if click_report:
                features["work_browser"]["plugin_clicks"] = json.loads(
                    click_report.read_text()
                )
            page.screenshot(
                path=automation / "browser.png", animations="disabled"
            )
            if ordinary:
                features["work_browser"].update(
                    check_revocation(page, agent, home, harness)
                )
                print(
                    "Saved site, revocation and denied visit verified.",
                    flush=True,
                )
            native_method = (
                native_dialog(agent, home, harness) if ordinary else None
            )
            if ordinary:
                refusal = check_native_denial(agent, home, harness)
                print(
                    "Computer use refused access:",
                    refusal["reason"],
                    flush=True,
                )
            native_panel(agent, ordinary=ordinary)
            page.screenshot(
                path=automation / "computer-use.png", animations="disabled"
            )
            features["computer_use"] = native_permissions(
                engine.parent / "harness"
            )
            features["computer_use"]["components_running"] = 3
            if ordinary:
                features["computer_use"]["work_method"] = native_method
                features["computer_use"]["denial"] = refusal
        browser.close()
        return {
            **features,
            **entries,
            "context": profile["context"],
            "maximum_output": profile["max_tokens"],
            "dflash": profile["dflash"],
            "preset": "Workspace essentials",
            "answered_greeting": True,
            "verified_workspace_file": True,
            "calls": calls,
        }


def capture_first_setup(engine, home, output):
    """Capture signed first-run recommendations before a server owns the port."""
    home.mkdir()
    port = 18767
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", port))
    conn = Connection(f"http://127.0.0.1:{port}/v1", secrets.token_urlsafe(32))
    with console(engine, home, conn) as ticket, sync_playwright() as pw:
        browser = pw.webkit.launch()
        page = browser.new_page(
            viewport={"width": 1280, "height": 850},
            locale="en-US",
            color_scheme="dark",
            reduced_motion="reduce",
        )
        page.goto(ticket)
        page.get_by_role("button", name="Server", exact=True).first.click()
        page.locator('#sidebar [data-page="setup"]').click()
        page.get_by_label("Setup action").select_option("serve")
        page.get_by_label("Weight package").select_option(
            "release:" + lts.WEIGHTS
        )
        scenes = page.locator(".setup-scenes")
        repo = scenes.get_by_role("button", name="Read a codebase")
        repo.click()
        expect(repo).to_have_attribute("aria-pressed", "true")
        expect(scenes).to_contain_text("32,768 tokens")
        expect(scenes.locator(".scene-result")).to_have_count(0)
        expect(page.get_by_label("Weight package")).to_have_value(
            "release:" + lts.WEIGHTS
        )
        expect(page.locator(".weight-channel")).to_contain_text(lts.TAG)
        expect(page.locator(".setup-readiness")).to_contain_text(
            "Ready to prepare and test on this Mac"
        )
        draft = page.get_by_role(
            "checkbox", name="Include DFlash2 draft weights"
        )
        expect(draft).to_be_disabled()
        expect(draft).not_to_be_checked()
        expect(
            page.get_by_role("button", name="Review configuration")
        ).to_be_enabled()
        page.mouse.move(0, 0)
        page.evaluate("document.fonts.ready")
        setup = setup_geometry(page)
        check_setup(setup)
        page.screenshot(path=output / "setup.png", animations="disabled")
        page.set_viewport_size({"width": REPORTED_SETUP_WIDTH, "height": 850})
        draft.scroll_into_view_if_needed()
        unchecked = setup_geometry(page)
        check_unchecked_setup(unchecked, draft_enabled=False)
        browser.close()
    return dict(
        setup=setup,
        setup_unchecked=unchecked,
        first_run=dict(
            captured_at=utc(),
            scenario="Read a codebase",
            context=32768,
            reference_visible=False,
            weight_release=lts.WEIGHTS,
            ready=True,
            server_started=False,
        ),
    )


def capture(image, tag, target, dest, *, paged_library=None):
    """Write screenshots only after a live file read, owner restart and key usage."""
    with (
        tempfile.TemporaryDirectory() as tmp,
        tempfile.TemporaryDirectory() as vol,
    ):
        home = Path(tmp)
        folder = home / ".evoninfer/work/workspace"
        folder.parent.parent.mkdir(mode=0o700)
        folder.mkdir(mode=0o700, parents=True)
        receipt = "EV-" + secrets.token_hex(4).upper()
        (folder / "release.txt").write_text(
            "Verification receipt: " + receipt + "\n"
        )
        with mounted(image, Path(vol)) as engine:
            info = plistlib.loads(
                (engine.parents[1] / "Info.plist").read_bytes()
            )
            if "v" + info["CFBundleShortVersionString"] != tag:
                raise ValueError("Mounted UI has the wrong version")
            click_report = None
            if version(tag)[:2] >= (0, 12):
                attempt = Path(".build/ui-signed") / tag / secrets.token_hex(8)
                attempt.mkdir(parents=True)
                (attempt / "run.json").write_text(
                    json.dumps(
                        dict(
                            tag=tag,
                            source=info["EvonSourceCommit"],
                            dmg_sha256=sha256(image),
                            started_at=utc(),
                        )
                    )
                )
                click_report = attempt / "browser-clicks.json"
            gate_work = click_report is not None and (
                version(tag)[:3] > (0, 12, 0)
                or int(info["CFBundleVersion"]) >= 33
            )
            # Keep the full Standard window on the single-slot LTS profile.
            options = (
                "--context",
                "65536",
                "--slots",
                "1",
                "--total-mib",
                "12288",
            )
            with serving(engine, target, home, options) as connection:
                url, _ = connection.credentials()
                store = Store(home / ".evoninfer/workspace.sqlite3")
                profile = preferences.read(store)
                profile["profile"].update(
                    port=urlsplit(url).port,
                    context=65536,
                    slots=1,
                    total_mib=12288,
                )
                preferences.save(store, profile)
                store.set("local_endpoint", url)
                # Let media emulation survive periodic settings refreshes.
                store.set("workspace_tone", "system")
                # Each name shown in Usage represents an actual authenticated call.
                for name in ("Home desk", "Build runner"):
                    key = keys.issue(store, name)["key"]
                    Connection(url, key).request(
                        "/v1/chat/completions",
                        "POST",
                        {
                            "model": "qwen4-35b-a3b",
                            "messages": [
                                {
                                    "role": "user",
                                    "content": "Reply with only the number 42.",
                                }
                            ],
                            "temperature": 0,
                            "reasoning_effort": "off",
                            "max_tokens": 64,
                        },
                        timeout=180,
                    )

                with sync_playwright() as pw, ExitStack() as stack:
                    browser = pw.webkit.launch()
                    page, agent, layout = open_work_profile(
                        stack,
                        browser,
                        engine,
                        home,
                        connection,
                        report=click_report.with_name("work-entry.json")
                        if gate_work
                        else None,
                        viewport={"width": 1440, "height": 950},
                        locale="en-US",
                        color_scheme="dark",
                        reduced_motion="reduce",
                    )
                    work = None
                    if work_audit.required(tag):
                        work = work_audit.WorkAudit(
                            page, agent, Path(".build/ui-signed") / tag / "work"
                        )
                        work.before_chat()
                    turns, _ = check_conversation(
                        agent,
                        agent.locator("[contenteditable=true]").first,
                        "tools",
                        receipt,
                        events=(
                            lambda: native_events(
                                home, engine.parent / "harness"
                            )
                        )
                        if click_report
                        else None,
                    )
                    if click_report:
                        layout["work_outputs"] = save_outputs(
                            turns,
                            click_report.with_name("standard-output.json"),
                        )
                    output = home / "images"
                    output.mkdir()

                    def screen(role):
                        page.mouse.move(0, 0)
                        page.evaluate("document.fonts.ready")
                        if role != "server":
                            expect(page.locator("#toast")).to_have_text(
                                "", timeout=10_000
                            )
                        page.screenshot(
                            path=output / (role + ".png"), animations="disabled"
                        )

                    screen("work")
                    if work:
                        layout["work_navigation"] = work.after_chat()
                    if version(tag) >= version("v0.5.0"):
                        agent.get_by_text(
                            "New Session", exact=True
                        ).first.click()
                        profile = connection.request("/nano/diagnostics")[
                            "engine_profile"
                        ]
                        standard = browser_dialog(
                            agent,
                            home=home,
                            harness=engine.parent / "harness",
                            evidence=click_report.with_name("standard.json")
                            if click_report
                            else None,
                            preset="Standard mode",
                            timeout_s=200,
                            page=page
                            if version(tag) > version("v0.5.0")
                            else None,
                        )
                        print("Standard browser receipt verified.", flush=True)
                        standard.update(
                            check_revocation(
                                page,
                                agent,
                                home,
                                engine.parent / "harness",
                                timeout_s=200,
                            )
                        )
                        layout["standard_browser"] = dict(
                            standard,
                            context=profile["context"],
                            dflash=profile["dflash"],
                            engine_version=profile["engine_version"],
                            weight_release=profile["weight_release"],
                            slots=profile["slots"],
                        )
                        print(
                            "Standard browser revocation verified.", flush=True
                        )
                        helper = engine.parent / "harness"
                        layout["standard_computer_use"] = {
                            "work_method": native_dialog(
                                agent, home, helper, preset="Standard mode"
                            ),
                            "denial": check_native_denial(
                                agent, home, helper, preset="Standard mode"
                            ),
                        }
                        print(
                            "Standard Mac permissions and denial verified.",
                            flush=True,
                        )
                    activate(
                        page.get_by_role("button", name="Server", exact=True)
                    )
                    activate(page.locator('[data-page="overview"]').first)
                    page.get_by_role(
                        "heading", name="Server overview"
                    ).wait_for()
                    wait_for_idle(connection)
                    before = connection.request("/nano/diagnostics")[
                        "runtime_id"
                    ]
                    restart = page.get_by_role(
                        "button", name="Restart engine", exact=True
                    )
                    # A refresh can replace a focused button before Enter reaches
                    # it. Require one real click and observe its HTTP result as
                    # well as the independent worker identity change below.
                    with page.expect_response(
                        lambda response: (
                            urlsplit(response.url).path == "/api/engine/restart"
                            and response.request.method == "POST"
                        ),
                        timeout=90_000,
                    ) as request:
                        restart.click()
                    if not request.value.ok:
                        error = request.value.json().get("error", {})
                        raise ValueError(
                            f"Restart engine returned HTTP {request.value.status} "
                            f"({error.get('message', 'unknown error')})"
                        )
                    deadline = time.monotonic() + 90
                    after = before
                    while after == before and time.monotonic() < deadline:
                        try:
                            after = connection.request("/nano/diagnostics")[
                                "runtime_id"
                            ]
                        except ConnectionError:
                            pass  # The loopback listener is briefly unavailable.
                        if after == before:
                            time.sleep(0.2)
                    if before == after:
                        raise ValueError(
                            "Clicking Restart engine left the old runtime active"
                        )
                    restart.wait_for()
                    screen("server")
                    activate(page.locator('[data-page="usage"]').first)
                    activity = connection.request("/nano/usage/1")["keys"]
                    for name in ("Home desk", "Build runner"):
                        row = next(
                            item for item in activity if item["name"] == name
                        )
                        if row["requests"] < 1:
                            raise ValueError(f"No recorded request for {name}")
                        page.get_by_role(
                            "rowheader", name=re.compile(re.escape(name))
                        ).wait_for()
                    screen("usage")
                    page.set_viewport_size({"width": 390, "height": 844})
                    page.get_by_role(
                        "heading", name="Usage by key"
                    ).scroll_into_view_if_needed()
                    screen("usage-mobile")
                    if layout_roles(tag):
                        page.set_viewport_size({"width": 1280, "height": 850})
                        activate(page.locator('#sidebar [data-page="setup"]'))
                        page.get_by_label("Setup action").select_option("serve")
                        page.get_by_label("Weight package").select_option(
                            "release:" + lts.WEIGHTS
                        )
                        draft_box = page.get_by_role(
                            "checkbox", name="Include DFlash2 draft weights"
                        )
                        expect(draft_box).to_be_disabled()
                        expect(
                            page.get_by_role(
                                "button", name="Review configuration"
                            )
                        ).to_be_enabled()
                        draft_box.scroll_into_view_if_needed()
                        layout["setup"] = setup_geometry(page)
                        check_setup(layout["setup"])
                        screen("setup")
                        page.set_viewport_size(
                            {"width": REPORTED_SETUP_WIDTH, "height": 850}
                        )
                        if draft_box.is_checked():
                            draft_box.press("Space")
                        expect(draft_box).not_to_be_checked()
                        expect(
                            page.get_by_role(
                                "button", name="Review configuration"
                            )
                        ).to_be_enabled()
                        layout["setup_unchecked"] = setup_geometry(page)
                        check_unchecked_setup(
                            layout["setup_unchecked"], draft_enabled=False
                        )
                        page.set_viewport_size({"width": 1280, "height": 850})
                        activate(
                            page.locator('#sidebar [data-page="settings"]')
                        )
                        expect(
                            page.locator("#profile-form .settings-group").first
                        ).to_be_visible()
                        layout["settings"] = settings_surface(page)
                        check_settings(layout["settings"])
                        if version(tag) > version("v0.5.0"):
                            expect(
                                page.get_by_text(
                                    f"EvonWork {info['CFBundleShortVersionString']} · Build {info['CFBundleVersion']}",
                                    exact=True,
                                )
                            ).to_be_visible()
                        screen("settings")
                        if version(tag) >= version("v0.6.0"):
                            page.set_viewport_size(
                                {"width": 1440, "height": 950}
                            )
                            layout["selfcheck"] = check_selfcheck_export(
                                page, home, store, connection
                            )
                            screen("selfcheck")
                            print(
                                "Live self-check and JSON export verified.",
                                flush=True,
                            )
                    if version(tag) >= version("v0.10.3"):
                        layout["navigation"] = ui_audit.signed_review(
                            page, Path(".build/ui-signed") / tag
                        )
                    browser.close()
                if gate_work:
                    layout["queued_work_outputs"] = queued_read(
                        engine,
                        home / "queued-entry",
                        connection,
                        click_report.with_name("queued-output.json"),
                    )
                    layout["native_work_entry"] = native_work_entry(
                        engine,
                        home / "native-entry",
                        connection,
                        click_report.with_name("native-entry.json"),
                    )
            if version(tag) >= version("v0.3.1"):
                layout["small_window_work"] = check_small_window(
                    engine,
                    home / "small-window",
                    target,
                    folder,
                    receipt,
                    click_report=click_report,
                    entry_report=click_report.with_name(
                        "small-window-entry.json"
                    )
                    if gate_work
                    else None,
                    automation=output
                    if version(tag) >= version("v0.4.0")
                    else None,
                    ordinary=version(tag) > version("v0.4.0"),
                    all_websites=version(tag) > version("v0.5.0"),
                )
            if paged_library:
                layout["paged_work"] = check_small_window(
                    engine,
                    home / "paged-work",
                    paged_library,
                    folder,
                    receipt,
                    paged_library=paged_library,
                )
            if version(tag) >= version("v0.7.0"):
                layout.update(
                    capture_first_setup(engine, home / "first-run", output)
                )
        if version(tag) >= version("v0.10.3"):
            previous = max(
                (
                    p
                    for p in dest.parent.glob("v*")
                    if version(p.name) < version(tag)
                ),
                key=lambda p: version(p.name),
            )
            with sync_playwright() as pw, pw.webkit.launch() as browser:
                layout["visual_diff"] = ui_audit.compare_gallery(
                    browser.new_page(), previous, output
                )
        dest.mkdir(exist_ok=True, parents=True)
        images = {}
        for path in sorted(output.glob("*.png")):
            raw = path.read_bytes()
            width, height = struct.unpack(">II", raw[16:24])
            images[path.stem] = dict(
                sha256=hashlib.sha256(raw).hexdigest(),
                width=width,
                height=height,
            )
            (dest / path.name).write_bytes(raw)
        manifest = dict(
            tag=tag,
            build=info["CFBundleVersion"],
            source=info["EvonSourceCommit"],
            dmg_sha256=sha256(image),
            captured_at=utc(),
            renderer="WebKit, signed client sidecar, one image pixel per CSS pixel",
            checks=dict(
                before_restart=before,
                after_restart=after,
                workspace_file_verified=True,
                usage_keys_seen=2,
                **layout,
            ),
            images=images,
        )
        (dest / "capture.json").write_text(
            json.dumps(manifest, indent=2) + "\n"
        )
        # Keep every completed observation even on a missed deadline.
        if gate_work:
            check_work_latency(manifest["checks"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    for flag in ("image", "target", "output"):
        parser.add_argument("--" + flag, type=Path, required=True)
    args = parser.parse_args()
    version(args.tag)
    capture(
        args.image.resolve(),
        args.tag,
        args.target.resolve(),
        args.output,
        paged_library=args.target.resolve(strict=True),
    )
