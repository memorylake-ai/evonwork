"""Render every navigation destination at the Mac window boundaries."""

import os
import sys
from pathlib import Path

import pytest
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import ui_audit as audit  # noqa: E402

pytestmark = pytest.mark.browser


@pytest.mark.parametrize("engine", ["webkit", "chromium"])
def test_navigation_matrix(engine, system):
    system.store.set("local_endpoint", system.url)
    system.store.set("workspace_tone", "system")
    folder = os.environ.get("EVON_VISUAL_EVIDENCE")
    with sync_playwright() as pw, getattr(pw, engine).launch() as browser:
        page = browser.new_page(reduced_motion="reduce")
        failures = []
        page.on("pageerror", lambda error: failures.append(str(error)))
        page.route(
            "**/api/bot",
            lambda route: route.fulfill(
                json=dict(available=True, conflict=True)
            ),
        )
        page.goto(system.studio.launch_url())
        page.locator("#bot-surface").wait_for()
        page.evaluate(
            "document.documentElement.setAttribute('data-native-toolbar','')"
        )
        records = {}
        for w, h in audit.SIZES:
            page.set_viewport_size(dict(width=w, height=h))
            for tone in ("dark", "light"):
                key = f"{engine}-{w}-{tone}"
                dest = Path(folder) / key if folder else None
                page.emulate_media(color_scheme=tone)
                page.evaluate(
                    """async tone => {
                    const {setTone} = await import('/signal.js');
                    setTone(tone);
                    window.dispatchEvent(new CustomEvent('evon-workspace-mode',{detail:'bot'}));
                }""",
                    tone,
                )
                page.locator("#bot-surface .work-entry button").first.wait_for(
                    timeout=5000
                )
                records[key + "-work"] = audit.inspect(page, "work", dest)
                page.evaluate(
                    "window.dispatchEvent(new CustomEvent('evon-workspace-mode',{detail:'server'}))"
                )
                for name, row in audit.visit(page, dest).items():
                    records[key + "-" + name] = row
        assert not failures
        audit.check(records)
