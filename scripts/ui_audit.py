"""Shared rendered checks for the Studio fixture and the mounted Mac console."""

import hashlib
import json
from pathlib import Path

import work_audit

PAGES = (
    "overview",
    "profiles",
    "playground",
    "usage",
    "datasets",
    "runs",
    "reports",
    "hardware",
    "traces",
    "setup",
    "settings",
    "connection",
    "guide",
)
SIZES = ((1280, 810), (720, 460), (1512, 942))
PROBE = (
    Path(__file__)
    .with_name("ui_probe.js")
    .read_text()
    .strip()
    .removesuffix(";")
)


def inspect(page, name, folder=None):
    """Probe visible controls before and after scrolling, then retain the initial view."""
    page.evaluate("document.fonts.ready")
    page.evaluate(
        "() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))"
    )
    result = page.evaluate(PROBE)
    if page.evaluate("document.documentElement.scrollHeight > innerHeight + 1"):
        page.evaluate(
            "window.scrollTo({top:document.documentElement.scrollHeight,behavior:'instant'})"
        )
        page.evaluate(
            "() => new Promise(resolve => requestAnimationFrame(() => resolve()))"
        )
        bottom = page.evaluate(PROBE)
        result["issues"].extend(
            "scrolled: " + item for item in bottom["issues"]
        )
        page.evaluate("window.scrollTo({top:0,behavior:'instant'})")
    if not result["tested"]:
        result["issues"].append("No interactive controls checked")
    if folder:
        folder.mkdir(parents=True, exist_ok=True)
        raw = page.screenshot(
            path=folder / f"{name}.png", animations="disabled"
        )
        result["sha256"] = hashlib.sha256(raw).hexdigest()
    return result


def visit(page, folder=None):
    """Use actual sidebar controls. Fail if a new route has no reviewed case."""
    inventory = page.locator("#sidebar [data-page]").evaluate_all(
        "els => els.map(e=>e.dataset.page)"
    )
    if inventory != list(PAGES):
        raise ValueError(f"Sidebar coverage changed: {inventory}")
    results = {}
    for name in PAGES:
        if page.viewport_size["width"] < 760:
            page.locator("#topbar .mobilemenu").click()
        item = page.locator(f'#sidebar [data-page="{name}"]')
        item.click(timeout=5000)
        page.wait_for_function(
            """name => document.querySelector('#sidebar .current')?.dataset.page === name &&
          document.querySelector('#main')?.innerText.trim().length > 0 && !document.querySelector('#main .loading')""",
            arg=name,
            timeout=8000,
        )
        page.mouse.move(0, 0)
        results[name] = inspect(page, name, folder)
    return results


def check(rows):
    """Report every detected defect in a single run."""
    failures = {
        key: row["issues"] for key, row in rows.items() if row["issues"]
    }
    if failures:
        raise ValueError(f"Layout defects: {failures}")


def signed_review(page, folder):
    """Retain every route locally. Publish only geometry and image digests."""
    page.set_viewport_size(dict(width=1280, height=810))
    folder.mkdir(parents=True, exist_ok=True)
    rows = visit(page, folder)
    check(rows)
    return rows


def compare_gallery(page, old, new):
    """Compare the same signed roles. Ignore tiny channel noise, retain all changes."""
    import base64

    diff = {}
    for path in sorted(new.glob("*.png")):
        before = old / path.name
        if not before.exists():
            continue
        pair = [p.read_bytes() for p in (before, path)]
        changed = page.evaluate(
            """async urls => {
            const load = async url => {
                const img = new Image();
                img.src = 'data:image/png;base64,'+url;
                await img.decode();
                const canvas = document.createElement('canvas');
                canvas.width=320; canvas.height=200;
                const c = canvas.getContext('2d');
                c.drawImage(img,0,0,320,200);
                return c.getImageData(0,0,320,200).data;
            };
            const a=await load(urls[0]), b=await load(urls[1]);
            let changed=0;
            for(let i=0;i<a.length;i+=4)
                if([0,1,2].some(j=>Math.abs(a[i+j]-b[i+j])>24)) changed++;
            return changed;
        }""",
            [base64.b64encode(data).decode() for data in pair],
        )
        diff[path.stem] = dict(
            previous=hashlib.sha256(pair[0]).hexdigest(),
            current=hashlib.sha256(pair[1]).hexdigest(),
            changed=changed,
        )
    return {"baseline": old.name, "roles": diff}


def validate_review(receipt, previous):
    """Require per-route geometry and an explicit review of all paired captures."""
    checks = receipt["checks"]
    if work_audit.required(receipt["tag"]):
        work_audit.validate(checks.get("work_navigation"))
    rows = checks.get("navigation", {})
    if set(rows) != set(PAGES):
        raise ValueError("Incomplete signed navigation audit")
    for name, row in rows.items():
        if not (
            row.get("width") == 1280
            and row.get("height") == 810
            and row.get("issues") == []
            and type(row.get("tested")) is int
            and type(row.get("controls")) is int
            and 0 < row["tested"] <= row["controls"]
            and len(row.get("sha256", "")) == 64
        ):
            raise ValueError(f"Invalid signed layout for {name}")
    diff = checks.get("visual_diff", {})
    roles = diff.get("roles", {})
    if diff.get("baseline") != previous["tag"] or set(roles) != set(
        receipt["images"]
    ):
        raise ValueError("Missing signed gallery comparison")
    for role, pair in roles.items():
        if not (
            pair.get("previous") == previous["images"][role]["sha256"]
            and pair.get("current") == receipt["images"][role]["sha256"]
            and type(pair.get("changed")) is int
            and 0 <= pair["changed"] <= 64000
        ):
            raise ValueError(f"Invalid comparison for {role}")
    if checks.get("reviewed_sha256") != review_digest(receipt):
        raise ValueError(
            "Review the exact gallery and navigation captures before publishing"
        )


def review_digest(receipt):
    """Bind the review to the signed image, source and paired screenshots."""
    checks = receipt["checks"]
    payload = [
        receipt["tag"],
        receipt["source"],
        receipt["dmg_sha256"],
        checks["navigation"],
        checks["visual_diff"],
    ]
    if work_audit.required(receipt["tag"]):
        payload.append(checks.get("work_navigation"))
    return hashlib.sha256(
        json.dumps(payload, sort_keys=True).encode()
    ).hexdigest()


def approve(tag):
    """Call after reviewing the full-size local PNGs from the signed run."""
    from release_qualification import version

    root = Path(__file__).resolve().parents[1]
    version(tag)
    gallery = root / "website/public/assets/releases" / tag
    path = gallery / "capture.json"
    receipt = json.loads(path.read_bytes())
    previous = max(
        (
            p
            for p in gallery.parent.glob("v*")
            if version(p.name) < version(tag)
        ),
        key=lambda p: version(p.name),
    )
    prior = json.loads((previous / "capture.json").read_bytes())
    if receipt["tag"] != tag or prior["tag"] != previous.name:
        raise ValueError("Capture tag mismatch")
    checks = receipt["checks"]
    groups = [
        (root / ".build/ui-signed" / tag, checks["navigation"]),
        (gallery, receipt["images"]),
        (previous, prior["images"]),
    ]
    if work_audit.required(tag):
        work_audit.validate(checks.get("work_navigation"))
        groups.append(
            (
                root / ".build/ui-signed" / tag / "work",
                checks["work_navigation"],
            )
        )
    for folder, rows in groups:
        for name, row in rows.items():
            image = folder / f"{name}.png"
            if hashlib.sha256(image.read_bytes()).hexdigest() != row["sha256"]:
                raise ValueError(f"Capture changed since review: {image}")
    checks["reviewed_sha256"] = review_digest(receipt)
    validate_review(receipt, prior)
    path.write_text(json.dumps(receipt, indent=2, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    import argparse

    cli = argparse.ArgumentParser(
        description="Confirm visual review after inspecting all signed captures at actual size."
    )
    cli.add_argument("--approve", required=True)
    approve(cli.parse_args().approve)
