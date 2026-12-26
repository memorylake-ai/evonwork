"""Exercise embedded Work and the surrounding Studio controls without sending extra prompts."""

import hashlib
import re
from pathlib import Path

from release_qualification import version

SIZES = ((1280, 810), (720, 460), (1512, 942))
TONES = ("light", "dark")
VIEWS = (
    "home",
    "sidebar",
    "draft",
    "plugins",
    "automation",
    "chat",
    "trajectory",
    "activity",
    "storage",
    "permissions",
)
PROBE = (
    Path(__file__)
    .with_name("work_probe.js")
    .read_text()
    .strip()
    .removesuffix(";")
)
FRAME = """(frame, points) => {
  const box=frame.getBoundingClientRect(), doc=frame.ownerDocument;
  const issues=[];
  if (box.left < -1 || box.top < -1 || box.right > doc.defaultView.innerWidth+1 ||
      box.bottom > doc.defaultView.innerHeight+1) issues.push('frame outside window');
  const translated=points.map(([x,y])=>[x+box.left,y+box.top]);
  if(translated.some(([x,y])=>doc.elementFromPoint(x,y)!==frame)) issues.push('frame covered');
  return {issues,translated};
}"""


def required(tag):
    """Keep shipped 0.10.3 receipt hashes intact, including for offline audits."""
    return version(tag) > version("v0.10.3")


def inventory():
    """Enumerate the signed Work matrix independently of traversal."""
    return {
        f"{view}-{w}-{tone}": (w, h, tone)
        for view in VIEWS
        for w, h in SIZES
        for tone in TONES
    }


def validate(rows):
    """Reject partial matrices, stale dimensions and unreadable or untested screens."""
    cases = inventory()
    if not isinstance(rows, dict) or set(rows) != set(cases):
        raise ValueError("Incomplete signed Work coverage")
    for key, (width, height, tone) in cases.items():
        row = rows[key]
        if not (
            isinstance(row, dict)
            and row.get("viewport") == [width, height]
            and row.get("tone") == tone
            and row.get("issues") == []
            and type(row.get("controls")) is int
            and type(row.get("tested")) is int
            and 0 < row["tested"] <= row["controls"]
            and row.get("width") == width
            and type(row.get("height")) is int
            and 240 <= row["height"] <= height
            and isinstance(row.get("sha256"), str)
            and re.fullmatch("[0-9a-f]{64}", row["sha256"])
        ):
            raise ValueError(f"Invalid Work geometry for {key}")


def inspect(page, root, *, embedded):
    """Hit-test inner controls and project each center through both frame boundaries."""
    row = root.evaluate(PROBE)
    points = row.pop("points")
    if embedded:
        outer = page.locator("#bot-client")
        for frame in (
            page.frame_locator("#bot-client").locator("iframe"),
            outer,
        ):
            result = frame.evaluate(FRAME, points)
            row["issues"].extend(result["issues"])
            points = result["translated"]
    return row


class WorkAudit:
    """Capture existing signed test states with the real nested Work client."""

    def __init__(self, page, agent, folder):
        self.page = page
        self.agent = agent
        self.folder = folder
        self.rows = {}
        folder.mkdir(parents=True, exist_ok=True)

    def matrix(self, name, root=None):
        """Return to the original size, chrome and appearance after each state."""
        page = self.page
        size = page.viewport_size
        embedded = root is None
        if embedded:
            root = self.agent.locator("body")
        page.mouse.move(0, 0)
        native = page.evaluate(
            "document.documentElement.hasAttribute('data-native-toolbar')"
        )
        if embedded:
            page.evaluate(
                "document.documentElement.setAttribute('data-native-toolbar','')"
            )
        for w, h in SIZES:
            page.set_viewport_size(dict(width=w, height=h))
            for tone in TONES:
                key = f"{name}-{w}-{tone}"
                page.emulate_media(color_scheme=tone)
                page.evaluate(
                    "async t=>(await import('/signal.js')).setTone(t)", tone
                )
                dark = (
                    "[data-ds-dark-theme]"
                    if tone == "dark"
                    else ":not([data-ds-dark-theme])"
                )
                self.agent.locator(
                    f'html[data-evoninfer-tone="{tone}"] body{dark}'
                ).wait_for(state="attached", timeout=5000)
                target = root
                if name == "sidebar":
                    target = self.sidebar(w)
                row = inspect(page, target, embedded=embedded)
                if name in (
                    "storage",
                    "permissions",
                    "plugins",
                    "automation",
                    "trajectory",
                    "activity",
                ):
                    self.check_scroll(target, row, embedded)
                if name == "activity":
                    for action in ("Chat storage", "Open request traces"):
                        target.get_by_role(
                            "button", name=action, exact=True
                        ).click(trial=True, timeout=3000)
                if name in ("home", "draft", "chat"):
                    editor = self.agent.locator("[contenteditable=true]").first
                    if not editor.evaluate("""e=>{const r=e.getBoundingClientRect();return r.width>0 && r.height>0 &&
                        r.top>=-1 && r.bottom<=innerHeight+1 && r.left>=-1 && r.right<=innerWidth+1}"""):
                        row["issues"].append("composer outside window")
                raw = page.screenshot(
                    path=self.folder / f"{key}.png", animations="disabled"
                )
                if page.locator("html").get_attribute("data-tone") != tone:
                    raise ValueError(f"Appearance changed during {key}")
                self.rows[key] = dict(
                    row,
                    viewport=[w, h],
                    tone=tone,
                    sha256=hashlib.sha256(raw).hexdigest(),
                )
                if name == "sidebar":
                    self.restore_sidebar(w)
        page.evaluate(
            "n=>document.documentElement.toggleAttribute('data-native-toolbar',n)",
            native,
        )
        page.set_viewport_size(size)

    def check_scroll(self, root, row, embedded):
        """Inspect scrollable content without clicking hidden or disabled actions."""
        offsets = root.evaluate("""root => [root,...root.querySelectorAll('*')].flatMap((el,i)=>{
            if (el.scrollHeight<=el.clientHeight+1 || !el.clientHeight ||
                !['auto','scroll'].includes(getComputedStyle(el).overflowY)) return [];
            const top=el.scrollTop;
            el.scrollTo({top:el.scrollHeight,behavior:'instant'});
            return [[i,top]];
        })""")
        if offsets:
            bottom = inspect(self.page, root, embedded=embedded)
            row["issues"].extend(
                "scrolled: " + item for item in bottom["issues"]
            )
            root.evaluate(
                """(root,offsets)=>{
                const nodes=[root,...root.querySelectorAll('*')];
                for(const [i,top] of offsets) nodes[i]?.scrollTo({top,behavior:'instant'});
            }""",
                offsets,
            )

    def sidebar(self, width):
        """Keep the drawer mask out of the covered-control check."""
        if width == 720:
            self.agent.locator("[data-sidebar-opener]").first.click(
                timeout=5000
            )
            drawer = self.agent.locator(
                '[data-shortcut-modal="sidebar"][aria-modal=true]'
            )
            drawer.get_by_role("button", name="Plugins", exact=True).wait_for()
            return drawer
        # WebKit can apply the new tone before the narrow drawer has been
        # replaced by the desktop sidebar. Dispatch only once its toggle exists.
        self.agent.get_by_role("button", name="Plugins", exact=True).wait_for(
            timeout=5000
        )
        self.agent.locator("[data-sidebar-toggle]").first.wait_for(
            state="visible", timeout=5000
        )
        self.page.evaluate(
            "window.dispatchEvent(new Event('evoninfer-sidebar'))"
        )
        self.agent.locator("[data-sidebar-collapsed]").first.wait_for(
            state="attached", timeout=5000
        )
        return self.agent.locator("body")

    def restore_sidebar(self, width):
        """Return to the same layout before changing appearance or size."""
        if width == 720:
            self.agent.locator(
                '[data-shortcut-modal="sidebar"] [data-sidebar-toggle]'
            ).click(timeout=5000)
            self.agent.locator(
                '[data-shortcut-modal="sidebar"][aria-modal=true]'
            ).wait_for(state="hidden")
            return
        self.page.evaluate(
            "window.dispatchEvent(new Event('evoninfer-sidebar'))"
        )
        self.agent.get_by_role("button", name="Plugins", exact=True).wait_for(
            timeout=5000
        )

    def before_chat(self):
        """Test a long unsent draft, sidebar navigation and fully loaded tool pages."""
        agent = self.agent
        self.matrix("home")
        self.matrix("sidebar")
        editor = agent.locator("[contenteditable=true]").first
        editor.fill("请整理以下文件并说明变更。 " + "workspace/" * 22)
        self.matrix("draft")
        editor.fill("")
        agent.get_by_role("button", name="Plugins", exact=True).click()
        agent.get_by_text("Built-in plugin settings", exact=True).wait_for()
        agent.get_by_role(
            "switch", name="Enable Computer use", exact=True
        ).wait_for()
        self.matrix("plugins")
        agent.get_by_text("Automation tasks", exact=True).first.click()
        agent.locator('[data-testid="task-manager-page"]').wait_for()
        agent.get_by_text("New automation task", exact=True).first.wait_for()
        self.matrix("automation")
        agent.get_by_text("New Session", exact=True).first.click()
        editor.wait_for(state="visible")

    def after_chat(self):
        """Use the graded turn, real trajectory, model inspector and read-only dialogs."""
        agent = self.agent
        self.matrix("chat")
        agent.get_by_text("Trajectory", exact=True).first.click()
        agent.locator("[data-trajectory-scroll]").first.wait_for()
        self.matrix("trajectory")
        agent.get_by_text("Chat", exact=True).first.click()
        agent.locator("[contenteditable=true]").first.wait_for()
        self.host_views()
        validate(self.rows)
        return self.rows

    def host_views(self):
        """Use the same Work overlays in fixture tests and mounted builds."""
        page = self.page
        toggle = page.get_by_role("button", name="Model activity", exact=True)
        toggle.click()
        panel = page.locator("#bot-inspector")
        panel.wait_for()
        self.matrix("activity", panel)
        panel.get_by_role("button", name="Chat storage", exact=True).click()
        self.dialog("storage", "Chat storage")
        toggle.click()
        page.get_by_role("button", name="Work permissions", exact=True).click()
        self.dialog("permissions", "Work permissions")

    def dialog(self, name, title):
        """Inspect a modal without treating the deliberately inert background as broken."""
        dialog = self.page.get_by_role("dialog", name=title)
        dialog.wait_for()
        if name == "permissions":
            dialog.locator(
                "#mac-permissions [data-permission=screen]"
            ).wait_for()
            dialog.locator("#mac-permissions[aria-busy=true]").wait_for(
                state="hidden"
            )
        self.matrix(name, dialog)
        dialog.get_by_role("button", name="Close dialog").click()
        dialog.wait_for(state="hidden")
