"""Work-specific coverage before signing and when reviewing the installed client."""

import json
import os
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import ui_audit  # noqa: E402
import ui_gate  # noqa: E402
import work_audit as work  # noqa: E402


def test_work_receipt_is_required_and_bound_to_review():
    base = ROOT / "website/public/assets/releases"
    original = json.loads((base / "v0.10.3/capture.json").read_bytes())
    prior = json.loads((base / "v0.10.2/capture.json").read_bytes())
    ui_audit.validate_review(original, prior)
    assert not work.required("v0.10.3")
    original["tag"] = "v0.10.4-preview.1"
    checks = original["checks"]
    with pytest.raises(ValueError, match="Incomplete signed Work"):
        ui_audit.validate_review(original, prior)
    rows = checks["work_navigation"] = {
        name: dict(
            width=w,
            height=h,
            tone=tone,
            viewport=[w, h],
            controls=8,
            tested=5,
            issues=[],
            sha256="b" * 64,
        )
        for name, (w, h, tone) in work.inventory().items()
    }
    assert len(rows) == 60
    assert work.SIZES == ui_audit.SIZES
    checks["reviewed_sha256"] = ui_audit.review_digest(original)
    ui_audit.validate_review(original, prior)
    row = rows["chat-720-light"]
    for field, value in (
        ("tested", False),
        ("tested", 0),
        ("tested", 9),
        ("issues", ["covered"]),
        ("viewport", [1280, 810]),
        ("tone", "dark"),
        ("sha256", "x" * 64),
    ):
        saved = row[field]
        row[field] = value
        with pytest.raises(ValueError, match="Invalid Work geometry"):
            ui_audit.validate_review(original, prior)
        row[field] = saved
    row["sha256"] = "a" * 64
    with pytest.raises(ValueError, match="Review the exact"):
        ui_audit.validate_review(original, prior)
    del rows["automation-1512-dark"]
    with pytest.raises(ValueError, match="Incomplete signed Work"):
        ui_audit.validate_review(original, prior)


def test_work_matrix_cannot_be_skipped(tmp_path, monkeypatch):
    import re

    assert set(ui_gate.work_inventory()) == set(work.VIEWS)
    with monkeypatch.context() as patch:
        patch.setattr(work, "VIEWS", (*work.VIEWS, "new_unchecked_screen"))
        with pytest.raises(ValueError, match="registered Work state"):
            ui_gate.inventory()
    tests = {
        name
        for mod in ui_gate.TESTS
        for name in re.findall(
            r"^def (test_\w+)\(", (ROOT / f"tests/{mod}.py").read_text(), re.M
        )
    }
    tests.update(
        (
            "test_navigation_matrix[webkit]",
            "test_navigation_matrix[chromium]",
            "test_work_matrix[webkit]",
        )
    )
    xml = tmp_path / "checks.xml"
    xml.write_text(
        "<testsuite>"
        + "".join(f'<testcase name="{n}"/>' for n in tests)
        + "</testsuite>"
    )
    with pytest.raises(ValueError, match="Both browser"):
        ui_gate.verify_tests(xml)


@pytest.mark.browser
@pytest.mark.parametrize("engine", ["webkit", "chromium"])
def test_work_matrix(engine, system, tmp_path):
    """Exercise the real shell and a disposable nested editor. The signed run uses the bundled app."""
    from playwright.sync_api import sync_playwright

    system.store.set("local_endpoint", system.url)
    system.store.set("workspace_tone", "system")
    root = Path(os.environ.get("EVON_VISUAL_EVIDENCE", tmp_path))
    static = ROOT / "src/evoninfer/static"
    with sync_playwright() as pw, getattr(pw, engine).launch() as browser:
        page = browser.new_page(
            locale="en-US", color_scheme="dark", reduced_motion="reduce"
        )
        errors = []
        page.on("pageerror", lambda err: errors.append(str(err)))

        def stub(url, data):
            page.route("**/" + url, lambda route: route.fulfill(json=data))

        stub(
            "api/bot",
            dict(
                available=True,
                ready=True,
                model="Qwen",
                calls=[
                    dict(
                        status=200,
                        elapsed_ms=600,
                        outcome="complete",
                        request_id=f"req_{i:032d}",
                    )
                    for i in range(40)
                ],
                browser_plugin=True,
                computer_plugin=True,
            ),
        )
        stub("api/bot/sites", dict(mode="ask", sites=["https://example.org"]))
        stub("api/bot/mac-permission", dict(accessibility=False, screen=False))
        stub(
            "api/bot/storage",
            dict(
                items=[dict(id="", path="/local/" + "folder/" * 20)],
                active="",
                selected="",
                mac=True,
            ),
        )
        page.route(
            "**/bot/frame",
            lambda r: r.fulfill(
                content_type="text/html",
                body="""
            <!doctype html><link rel="stylesheet" href="/bot-frame.css">
            <script defer src="/bot-frame.js"></script><iframe src="/work-test"></iframe>""",
            ),
        )
        page.route(
            "**/work-test",
            lambda r: r.fulfill(
                content_type="text/html",
                body="""
            <!doctype html><script defer src="/work-theme.js"></script>
            <body><button>New Session</button><div contenteditable="true">Draft</div></body>""",
            ),
        )
        page.route(
            "**/work-theme.js",
            lambda r: r.fulfill(
                content_type="text/javascript",
                body=(static / "harness-theme.js").read_text(),
            ),
        )
        page.goto(system.studio.launch_url())
        agent = page.frame_locator("#bot-client").frame_locator("iframe")
        editor = agent.locator("[contenteditable=true]")
        editor.wait_for(timeout=8000)
        runner = work.WorkAudit(page, agent, root / engine / "work")
        runner.matrix("home")
        runner.host_views()
        assert len(runner.rows) == 24
        ui_audit.check(runner.rows)
        assert not errors
        # The inner frame still sees a clickable editor when an outer sheet covers it.
        page.evaluate("""()=>{const cover=document.createElement('div');
            cover.style.cssText='position:fixed;inset:0;z-index:99999';document.body.append(cover)}""")
        assert (
            "frame covered"
            in work.inspect(page, agent.locator("body"), embedded=True)[
                "issues"
            ]
        )


@pytest.mark.browser
@pytest.mark.parametrize("engine", ["webkit", "chromium"])
def test_work_scroll_boundaries(engine):
    """Reproduce the two overlay failures with the pinned public Work slots."""
    from playwright.sync_api import sync_playwright

    with sync_playwright() as pw, getattr(pw, engine).launch() as browser:
        page = browser.new_page(viewport=dict(width=720, height=460))
        page.set_content("""
          <html data-evoninfer-tone="dark"><style>
          body { margin:0 }
          [data-plugin-body] { height:120px; overflow:auto }
          [data-plugin-bar] { position:sticky; top:0; height:60px; background:white }
          [data-conversation-scroll] { position:relative; height:300px; --dsh-composer-height:120px }
          [data-conversation-composer-overlay] { height:100% }
          [data-trajectory-scroll] { height:100%; box-sizing:border-box; overflow:auto }
          [data-composer-seat] { height:var(--dsh-composer-height); position:absolute; bottom:0; width:100% }
          [data-request-run-index] { position:relative; width:16px; height:16px; overflow:visible }
          [data-request-run-index]::after { position:absolute; left:17px; content:attr(data-label); white-space:nowrap }
          </style><body>
          <section data-plugin-panel><div data-plugin-body>
            <div data-plugin-bar data-natural>Plugins</div>
            <div style="height:100px"></div>
            <button>Web search</button><div style="height:75px"></div>
          </div></section>
          <div data-conversation-scroll>
            <div data-conversation-composer-overlay><div data-trajectory-scroll>
              <button data-request-run-index="0" data-label="Request #1" aria-label="Request #1"></button>
            </div></div>
            <div data-composer-seat>Composer</div>
          </div></body></html>
        """)
        page.locator("[data-plugin-body]").evaluate("el=>el.scrollTop=500")
        body = page.locator("body")
        issues = body.evaluate(work.PROBE)["issues"]
        assert "trajectory under composer" in issues
        assert "covered BUTTON#1" in issues
        page.add_style_tag(path=ROOT / "src/evoninfer/static/harness-theme.css")
        for height in (85, 160):
            page.locator("[data-conversation-scroll]").evaluate(
                "(el,h)=>el.style.setProperty('--dsh-composer-height',h+'px')",
                height,
            )
            assert body.evaluate(work.PROBE)["issues"] == []
        page.get_by_role("button", name="Web search").click(timeout=2000)
        page.get_by_role("button", name="Request #1").click(timeout=2000)
        page.locator("[data-request-run-index]").evaluate(
            "e=>{e.textContent='Clipped text';e.style.overflow='hidden'}"
        )
        assert "clipped BUTTON#2" in body.evaluate(work.PROBE)["issues"]


@pytest.mark.browser
@pytest.mark.parametrize("engine", ["webkit", "chromium"])
def test_work_artifact_chart_and_isolation(engine):
    from playwright.sync_api import sync_playwright

    static = ROOT / "src/evoninfer/static"
    with sync_playwright() as pw, getattr(pw, engine).launch() as browser:
        page = browser.new_page(viewport={"width": 390, "height": 680})
        unexpected = []

        def fetch(route):
            url = route.request.url
            if url == "http://localhost/":
                return route.fulfill(
                    content_type="text/html",
                    body="<div id=host class=evon-artifact-view></div>",
                )
            if url == "http://localhost/_evoninfer/vendor/chart.umd.min.js":
                return route.fulfill(path=static / "vendor/chart.umd.min.js")
            unexpected.append(url)
            route.abort()

        page.route("**/*", fetch)
        page.goto("http://localhost/")
        page.add_style_tag(path=static / "harness-theme.css")
        for name in ("preview-source.js", "work-artifacts.js"):
            page.add_script_tag(path=static / name)
        page.evaluate(
            """html=>{
          window.cleanup=EvonArtifacts.preview(document.querySelector('#host'),{
            path:'report.html',data:()=>new TextEncoder().encode(html)});
        }""",
            """
        <script src="https://cdn.jsdelivr.net/npm/chart.js"></script>
        <button onclick="this.textContent=Chart.version">显示版本</button>
        <canvas id="graph"></canvas>
        <script>
        new Chart(document.getElementById('graph'),{type:'line',data:{
        labels:['A','B'],datasets:[{data:[1,3]}]},options:{animation:false}});
        try{parent.document.body.dataset.leak='yes'}catch{}
        </script>""",
        )
        frame = page.frame_locator("#host iframe")
        frame.get_by_text("显示版本").click()
        frame.get_by_text("4.5.1").wait_for(timeout=5000)
        assert frame.locator("canvas").evaluate(
            "c=>c.getContext('2d').getImageData(0,0,c.width,c.height).data.some(v=>v)"
        )
        assert page.locator("body").get_attribute("data-leak") is None
        assert page.locator(".evon-artifact-status").is_hidden()
        frame.locator("body").evaluate(
            "()=>fetch('https://example.invalid/').catch(()=>{})"
        )
        page.locator(".evon-artifact-status").wait_for(timeout=3000)
        assert not unexpected
        page.evaluate("window.cleanup()")
        assert not page.locator("iframe").count()


@pytest.mark.browser
@pytest.mark.parametrize("engine", ["webkit", "chromium"])
def test_work_waits_for_one_launch_then_retries_only_on_request(engine, system):
    from playwright.sync_api import expect, sync_playwright

    system.store.set("workspace_guide_seen", True)
    with sync_playwright() as pw, getattr(pw, engine).launch() as browser:
        page = browser.new_page()
        calls = []

        def launch(route):
            calls.append("start")
            route.fulfill(json=dict(starting=True))

        def wait(route):
            calls.append("wait")
            if len(calls) == 2:
                route.fulfill(json=dict(available=True, starting=True))
            elif len(calls) == 3:
                route.fulfill(
                    json=dict(available=True, error="Workspace exited")
                )
            else:
                route.fulfill(json=dict(ready=True, instance="second"))

        page.route("**/api/bot", lambda r: r.fulfill(json=dict(available=True)))
        page.route("**/api/bot/start", launch)
        page.route("**/api/bot/ready", wait)
        page.route(
            "**/bot/frame",
            lambda r: r.fulfill(
                content_type="text/html", body="<p>Workspace ready</p>"
            ),
        )
        page.goto(system.studio.launch_url())
        expect(page.get_by_text("Workspace exited")).to_be_visible()
        assert calls == ["start", "wait", "wait"]
        page.get_by_role("button", name="Try again").click()
        expect(
            page.frame_locator("#bot-client").get_by_text("Workspace ready")
        ).to_be_visible()
        assert calls == ["start", "wait", "wait", "start", "wait"]


@pytest.mark.browser
@pytest.mark.parametrize("engine", ["webkit", "chromium"])
@pytest.mark.parametrize(
    "scenario", ["send", "late-bridge", "draft", "restore", "error"]
)
def test_work_early_message(engine, system, scenario):
    """Delay the real frame bridge until after typing and queueing a message."""
    from playwright.sync_api import expect, sync_playwright

    system.store.set("local_endpoint", system.url)
    with sync_playwright() as pw, getattr(pw, engine).launch() as browser:
        page = browser.new_page(viewport={"width": 720, "height": 500})
        page.set_default_timeout(4500)
        pending = []
        bridge = []
        if scenario == "late-bridge":
            page.route("**/bot-frame.js", lambda r: bridge.append(r))
        page.route("**/api/bot", lambda r: r.fulfill(json={"available": True}))
        page.route(
            "**/api/bot/start", lambda r: r.fulfill(json={"starting": True})
        )
        page.route("**/api/bot/ready", lambda r: pending.append(r))
        page.route(
            "**/bot/frame",
            lambda r: r.fulfill(
                content_type="text/html",
                body="""<!doctype html><script defer src="/bot-frame.js"></script>
            <iframe src="/work-test" onload="window.childLoaded=true"></iframe>""",
            ),
        )
        page.route(
            "**/work-theme.js",
            lambda r: r.fulfill(
                content_type="text/javascript",
                body=(
                    ROOT / "src/evoninfer/static/harness-theme.js"
                ).read_text(),
            ),
        )
        saved = "Previous draft" if scenario == "restore" else ""
        page.route(
            "**/work-test",
            lambda r: r.fulfill(
                content_type="text/html",
                body="""<!doctype html><script defer src="/work-theme.js"></script>
            <body><button aria-label="Choose workspace">Default workspace</button>
            <button title="Choose the agent preset for your new task">Standard mode</button>
            <button aria-label="Access mode, current: Workspace Write"></button>
            <button aria-label="Select model, current Qwen">Qwen</button>
            <section data-composer-card>
            <div data-composer-input contenteditable="true" id="editor">"""
                + saved
                + """</div>
            <button id="submit" aria-label="Send message" disabled>0</button>
            </section>
            <script>
            const box=document.querySelector('#editor'), send=document.querySelector('#submit');
            box.onpaste=e=>{e.preventDefault();box.innerText=e.clipboardData.getData('text/plain');send.disabled=false;};
            send.onclick=()=>send.textContent=Number(send.textContent)+1;
            </script>""",
            ),
        )
        page.goto(system.studio.launch_url())
        field = page.get_by_role("textbox", name="New message")
        text = "分析季度数据 <b>Q1</b>"
        field.fill(text)
        field.dispatch_event("compositionstart")
        field.press("Enter")
        expect(field).to_be_editable()
        field.dispatch_event("compositionend")
        field.fill(text)
        field.press("Enter")
        expect(field).not_to_be_editable()
        if scenario == "draft":
            page.locator(".work-compose button.primary").click()
            expect(field).to_be_editable()
        assert len(pending) == 1
        if scenario == "error":
            pending[0].fulfill(
                json=dict(available=True, error="Workspace exited")
            )
            expect(
                page.get_by_text("Work is unavailable.", exact=False)
            ).to_be_visible()
            expect(field).to_have_value(text)
            page.get_by_role("button", name="Discard draft").click()
            expect(page.get_by_text("Workspace exited")).to_be_visible()
            return
        pending[0].fulfill(
            json=dict(available=True, ready=True, instance="one", model="Qwen")
        )
        frame = page.frame_locator("#bot-client").frame_locator("iframe")
        if scenario == "late-bridge":
            # Force the inner frame to load before the deferred wrapper.
            page.wait_for_function(
                "() => document.querySelector('#bot-client')?.contentWindow?.childLoaded"
            )
            assert len(bridge) == 1
            bridge[0].continue_()
        if scenario == "draft":
            page.get_by_role("button", name="Continue in Work").click()
        if scenario == "restore":
            expect(
                page.get_by_text("No message sent.", exact=False)
            ).to_be_visible()
            expect(field).to_have_value(text)
            page.get_by_role("button", name="Discard draft").click()
        expect(field).to_have_count(0)
        expect(frame.locator("#editor")).to_have_text(saved or text)
        expect(frame.locator("#submit")).to_have_text(
            "1" if scenario in ("send", "late-bridge") else "0"
        )


def test_renderer_warmup_removed_only_from_reviewed_asset(
    tmp_path, monkeypatch
):
    import hashlib

    import configure_work_harness as harness

    asset = tmp_path / "dsh-web-frontend/dist/assets/index-ghOpC9uV.js"
    asset.parent.mkdir(parents=True)
    sample = (
        b"for(const t of tB)e.codeToTokens(t.code,{lang:t.lang,"
        b'theme:"css-variables",tokenizeTimeLimit:0});'
    )
    timer = b"setTimeout(()=>{Ji()},0).unref?.();"
    real = b"function render(code){return Ji().codeToHtml(code)}"
    original = b"function init(e){" + sample + b"return e}" + timer + real
    asset.write_bytes(original)
    with pytest.raises(ValueError, match="renderer asset"):
        harness.defer_highlighting(tmp_path)
    assert asset.read_bytes() == original
    monkeypatch.setattr(
        harness, "RENDERER_SHA256", hashlib.sha256(original).hexdigest()
    )
    harness.defer_highlighting(tmp_path)
    assert asset.read_bytes() == b"function init(e){return e}" + real


def test_resolution_cache_is_local_to_installed_packages(tmp_path):
    import shutil
    import subprocess

    import configure_work_harness as harness

    node = shutil.which("node")
    if not node:
        pytest.skip("The Work resolution check uses Node.js")
    boot = tmp_path / "boot.cjs"
    boot.write_text(
        """
const assert = require("node:assert/strict");
const {resolve, sep} = require("node:path");
const {realpathSync, mkdirSync, symlinkSync, unlinkSync} = require("node:fs");
const canonicalPath = realpathSync;
let reads = 0;
function getDshRuntimeVersion() { return ++reads; }
function compileResolution(resolution) {
    return {
        dirs: resolution.entries.map(entry => ({realDir: canonicalPath(entry.packageDir)})),
        roots: resolution.entries.filter(e => e.scope === "installation").flatMap((entry) => prefixes(entry.packageDir))
    };
}
assert.equal(getDshRuntimeVersion(), getDshRuntimeVersion());
const entries = [{scope:"installation", packageDir:"runtime"}, {scope:"profile", packageDir:"user"}];
for (const name of ["first", "second"]) {
    mkdirSync(name);
    for (const {packageDir} of entries) symlinkSync(name, packageDir);
    const result = compileResolution({entries});
    assert.deepEqual(result.dirs.map(d => d.realDir), [realpathSync(name), realpathSync(name)]);
    assert.deepEqual(result.roots, [resolve("runtime") + sep, realpathSync(name) + sep]);
    for (const {packageDir} of entries) unlinkSync(packageDir);
}
"""
    )
    harness.prepare_resolution(boot)
    subprocess.run([node, boot], cwd=tmp_path, check=True, timeout=10)
    with pytest.raises(ValueError, match="Unsupported Harness"):
        harness.prepare_resolution(boot)
