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
                calls=[],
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
