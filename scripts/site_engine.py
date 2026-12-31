"""Render only dated upstream measurements bound to the current engine pin."""

import ast
import hashlib
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPO = "https://github.com/flyinweb/evonmaxinfer"
TAG = "v0.1.41-lts"
REVISION = "328ec43d9cf203f2267991e26af2ca8199dbae7e"
HOSTS = {"m1pro16g": "M1 Pro · 16 GiB", "m2max": "M2 Max"}
LEDGER = "v0_1_41_issue46_visible_text_dual_host.json"
SHA256 = "e3cb77b1dd6a757ec21a489c8c52cec69c9c23e9d895ceb409e34cd4ccfd3f12"


def metrics(raw, chip):
    """Keep visible text distinct from the first reasoning token and include misses."""
    if hashlib.sha256(raw).hexdigest() != SHA256:
        raise ValueError("Upstream engine measurement changed")
    record = json.loads(raw)
    row = record[chip]
    fixture = ROOT / "src/evoninfer/data/work-standard.json"
    warm, miss = row["fresh_scope_low"], row["fresh_scope_off"]
    if not (
        record["version"] == TAG[1:-4]
        and record["suite"]
        == "issue46_desktop_standard_40_visible_text_dual_host"
        and row["host_label"] == chip
        and row["status_has_40t"] is True
        and row["status_fixture_sha256_40t"]
        == row["fixture_sha256"]
        == record["fixture_sha256"]
        == hashlib.sha256(fixture.read_bytes()).hexdigest()
        and warm["reasoning_effort"] == "low"
        and miss["reasoning_effort"] == "off"
        and warm["user_scope"] != miss["user_scope"]
        and 0 < warm["cached_prompt_tokens"] <= warm["prompt_tokens"]
        and miss["cached_prompt_tokens"] == 0
        and all(
            sample["visible_preview"].strip()
            and 0
            < sample["first_token_ms"]
            <= sample["first_visible_text_ms"]
            <= sample["total_ms"]
            < math.inf
            for sample in (warm, miss)
        )
    ):
        raise ValueError("Missing or mismatched EvonWork preset evidence")
    return dict(
        first=f"{warm['first_visible_text_ms']:.2f}",
        uncached=f"{miss['first_visible_text_ms'] / 1000:.2f}",
        reuse=f"{warm['cached_prompt_tokens']:,} of {warm['prompt_tokens']:,}",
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
        engine_clock=f"{REPO}/blob/{REVISION}/CHANGELOG.md#L8-L13",
    )
    raw = (ROOT / "website/engine-evidence" / TAG / LEDGER).read_bytes()
    for chip, label in HOSTS.items():
        row = metrics(raw, chip)
        result.update({f"{chip}_{k}": v for k, v in row.items()})
        result[f"{chip}_name"] = label
        result[f"{chip}_source"] = (
            f"{REPO}/blob/{REVISION}/experiments/data/{LEDGER}"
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
                    data[chip + "_uncached"] + " s",
                )
            )
        if any(item not in page for item in required):
            raise ValueError(f"Missing LTS timing or evidence in {name}")
