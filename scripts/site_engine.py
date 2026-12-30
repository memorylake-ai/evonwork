"""Render only dated upstream measurements bound to the current engine pin."""

import ast
import hashlib
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SHAPES = (
    "standard_23t",
    "mixed_plugins_33t",
    "browser_focus_14t",
    "computer_focus_7t",
    "essentials_plugins_14t",
)
REPO = "https://github.com/flyinweb/evonmaxinfer"
TAG = "v0.1.37-lts"
REVISION = "858e460fff8d195f0db78307531330bada6f8629"
HOSTS = {
    "m1pro16g": (
        "M1 Pro · 16 GiB",
        "d4b6ded31ee293475cbd692ffd1c76b8b26fb2ba1fc61ae57cca6a427076d844",
    ),
    "m2max": (
        "M2 Max · 96 GiB",
        "ca18d84c040a7424578bb3bc1913ddd5c79cbb49ee90345d03e482b2cb57949a",
    ),
}


def metrics(raw, checksum):
    """Derive the range across every measured shape, including the slowest."""
    if hashlib.sha256(raw).hexdigest() != checksum:
        raise ValueError("Upstream engine measurement changed")
    record = json.loads(raw)
    catalog = record["issue_30_ttft_catalogs"]
    shapes = catalog["shapes"]
    if not (
        record["version"] == TAG[1:-4]
        and record["all_issues_passed"] is True
        and catalog["scope_isolation_ok"] is True
        and catalog["configured_cartridges"] == 9
        and catalog["pinned_cartridges"] == 8
        and tuple(s["shape"] for s in shapes) == SHAPES
        and all(
            s["ok"] is True
            and s["adapter"] == "evonwork"
            and 0 < s["cached_tokens"] <= s["prompt_tokens"]
            and 0 < s["streamed_ttft_ms"] < math.inf
            for s in shapes
        )
    ):
        raise ValueError("Missing or mismatched EvonWork preset evidence")
    times = [s["streamed_ttft_ms"] for s in shapes]
    return dict(
        first=f"{min(times):.0f}–{max(times):.0f}",
        startup=f"{record['server_startup_total_ms'] / 1000:.1f}",
        reuse=f"{min(s['cached_tokens'] / s['prompt_tokens'] for s in shapes):.1%}",
    )


def values():
    """Read constants without importing the desktop runtime during Vercel builds."""
    tree = ast.parse((ROOT / "src/evoninfer/engine/lts.py").read_text())
    pins = {
        n.targets[0].id: n.value.value
        for n in tree.body
        if isinstance(n, ast.Assign)
        and isinstance(n.targets[0], ast.Name)
        and isinstance(n.value, ast.Constant)
    }
    if pins.get("TAG") != TAG or pins.get("REVISION") != REVISION:
        raise ValueError("Refresh engine highlights and evidence for this LTS")
    result = dict(
        engine_lts=TAG,
        engine_release=f"{REPO}/releases/tag/{TAG}",
        engine_clock=f"{REPO}/blob/{REVISION}/crates/evon-server/examples/eval_evonwork_lts_issues.rs#L95-L158",
    )
    for chip, (label, digest) in HOSTS.items():
        raw = (
            ROOT / "website/engine-evidence" / TAG / f"{chip}.json"
        ).read_bytes()
        row = metrics(raw, digest)
        result.update({f"{chip}_{k}": v for k, v in row.items()})
        result[f"{chip}_name"] = label
        result[f"{chip}_source"] = (
            f"{REPO}/blob/{REVISION}/experiments/data/v0_1_37_{chip}_evonwork_lts.json"
        )
    return result


def check_pages(record, homepage, article):
    """Tie both current public surfaces to the engine in the signed app."""
    manifest = record.get("engine_release") or {}
    if (
        manifest.get("tag") != TAG
        or manifest.get("revision") != REVISION
        or manifest.get("repository") != "flyinweb/evonmaxinfer"
    ):
        raise ValueError("Website highlights differ from the signed engine")
    data = values()
    for name, page in (("homepage", homepage), ("release article", article)):
        required = [
            f' href="{data["engine_release"]}"',
            f' href="{data["engine_clock"]}"',
            TAG,
            "EvonMaxInfer",
        ]
        for chip in HOSTS:
            required.extend(
                (
                    f' href="{data[chip + "_source"]}"',
                    data[chip + "_first"] + " ms",
                    data[chip + "_startup"] + " s",
                )
            )
        if any(item not in page for item in required):
            raise ValueError(f"Missing LTS timing or evidence in {name}")
