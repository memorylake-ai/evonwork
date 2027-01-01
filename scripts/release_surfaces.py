"""Check the public installer, its product captures and the GitHub landing page."""

import argparse
import base64
import hashlib
import json
import math
import re
import struct
import subprocess
from pathlib import Path

import release_repository as repos
from console_layout import check_settings, check_setup, check_unchecked_setup
from release_qualification import (
    BASE_COMMIT,
    SIGNED_SOURCE,
    check_paged_work,
    version,
)

ROOT = Path(__file__).resolve().parents[1]
REPO = repos.REPO
ORIGIN = "https://evonwork.vercel.app"
ROLES = ("work", "server", "usage")
CLIENT_PATHS = (
    "desktop",
    "src/evoninfer",
    "native/fusion",
    "native/nanoattention",
    "native/evon-ple",
    "scripts/build_paged_reader.py",
    "scripts/build_adaptive_mma.py",
    "scripts/build_frozen_mma.py",
    "scripts/build_mma_metal.py",
    "scripts/stage_metal_reader.py",
    "scripts/measure_shared_kv.py",
    "tests/metal/mma_kv.swift",
    "tests/metal/mma_oracle.swift",
    "scripts/build_desktop.py",
    "scripts/build_native.py",
    "scripts/bundle_setup_engine.py",
    "scripts/bundle_office.py",
    "scripts/office-wheels.json",
    "scripts/bundle_bot_runtime.py",
    "scripts/index_work_runtime.mjs",
    "scripts/bundle_work_plugins.py",
    "scripts/configure_work_harness.py",
    "scripts/package_engine.py",
    "scripts/client_host.py",
    "scripts/desktop_updates.py",
    "scripts/sign_desktop.py",
)


def enabled(tag):
    """Require the publication contract starting with the first stable Mac client."""
    return version(tag) >= version("v0.2.0")


def layout_roles(tag):
    """Add setup and settings to the signed gallery from their first qualified release."""
    if version(tag) >= version("v0.6.0"):
        return ("setup", "settings", "browser", "computer-use", "selfcheck")
    if version(tag) >= version("v0.4.0"):
        return ("setup", "settings", "browser", "computer-use")
    return ("setup", "settings") if version(tag) >= version("v0.2.1") else ()


def featured_roles(tag):
    """Keep Work tool evidence visible on both GitHub surfaces from 0.5.0."""
    if version(tag) >= version("v0.6.0"):
        return (*ROLES, "browser", "computer-use", "selfcheck")
    if version(tag) >= version("v0.5.0"):
        return (*ROLES, "browser", "computer-use")
    return ROLES


def readme_matches(readme, tag, image):
    """Check the marked download section and its actually embedded product images."""
    section = re.search(
        r"<!-- current Mac release -->(.*?)<!-- end current Mac release -->",
        readme,
        re.DOTALL,
    )
    download = f"{repos.release_url(tag)}/releases/download/{tag}/{image}"
    if (
        not section
        or download not in section[1]
        or f"/blog/releases/{tag}/" not in section[1]
    ):
        raise ValueError(
            "GitHub README does not identify the current Mac installer and release notes"
        )
    for role in featured_roles(tag):
        if not re.search(
            r"!\[[^\]]+\]\("
            + re.escape(f"website/public/assets/releases/{tag}/{role}.png")
            + r"\)",
            section[1],
        ):
            raise ValueError(
                f"GitHub README lacks the current {role} screenshot"
            )


def check_browser_boundaries(browser, preset):
    """Verify both the model's answer and the site's view of the transaction."""
    if not (
        browser.get("preset") == preset
        and browser.get("visit_tool") == "browser_open"
        and browser.get("origin_approved") is True
        and type(browser.get("requests_before_approval")) is int
        and browser["requests_before_approval"] == 0
        and type(browser.get("form_submissions")) is int
        and browser["form_submissions"] == 1
        and browser.get("receipt_verified") is True
        and browser.get("saved_site_reference_verified") is True
        and browser.get("approval_after_removal") == "rejected"
        and type(browser.get("requests_after_removal")) is int
        and browser["requests_after_removal"] == 0
    ):
        raise ValueError(
            f"{preset} needs verified browser consent and revocation"
        )


INPUT_LIMIT_S = 0.5
NATIVE_INPUT_LIMIT_S = 1.0
FRESH_WORKSPACE_LIMIT_S = 3.0
REOPEN_WORKSPACE_LIMIT_S = 2.0
FIRST_OUTPUT_LIMIT_S = 2.0


def check_native_entry(entry):
    """Require the actual signed Mac window to accept text on each launch."""
    if (
        not isinstance(entry, dict)
        or set(entry) != {"fresh_s", "reopen_s"}
        or not all(
            type(v) in (int, float) and 0 < v < NATIVE_INPUT_LIMIT_S
            for v in entry.values()
        )
    ):
        raise ValueError(
            "Native Work must accept input in under 1 second on both launches"
        )


def check_work_entry(entry, *, fresh=False):
    """Require separate, finite host and ordered navigation observations."""
    fields = (
        "host_to_ticket_s",
        "host_to_input_s",
        "host_to_workspace_s",
        "navigation_to_start_ack_s",
        "navigation_to_frame_s",
        "navigation_to_editable_s",
    )
    if (
        not isinstance(entry, dict)
        or set(entry) != set(fields)
        or not all(
            type(v) in (int, float) and 0 < v < math.inf for v in entry.values()
        )
        or not (
            entry["host_to_ticket_s"] < entry["host_to_input_s"] < INPUT_LIMIT_S
            and entry["host_to_input_s"] < entry["host_to_workspace_s"]
            and (
                entry["host_to_workspace_s"] <= FRESH_WORKSPACE_LIMIT_S
                if fresh
                else entry["host_to_workspace_s"] < REOPEN_WORKSPACE_LIMIT_S
            )
            and entry["host_to_ticket_s"] + entry["navigation_to_editable_s"]
            <= entry["host_to_workspace_s"]
            and entry["navigation_to_start_ack_s"]
            <= entry["navigation_to_frame_s"]
            <= entry["navigation_to_editable_s"]
        )
    ):
        raise ValueError("Missing or inconsistent signed Work entry timings")


def check_work_outputs(turns, *, small=False):
    """Require each observed output independently, with no completion deadline here."""
    if not isinstance(turns, list) or len(turns) != (2 if small else 1):
        raise ValueError("Missing Work output timings")
    for index, turn in enumerate(turns):
        if not isinstance(turn, dict) or set(turn) != {
            "kind",
            "first_s",
            "complete_s",
            "read_verified",
        }:
            raise ValueError("Invalid Work output evidence")
        first, complete = turn["first_s"], turn["complete_s"]
        needs_read = not small or index == 1
        if not (
            turn["read_verified"] is needs_read
            and (
                turn["kind"] == "answer"
                or (needs_read and turn["kind"] == "read")
            )
            and type(first) in (float, int)
            and type(complete) in (float, int)
            and 0 < first < FIRST_OUTPUT_LIMIT_S
            and first <= complete < math.inf
        ):
            raise ValueError("Invalid or late first Work output")


def check_work_latency(checks):
    """Apply the same signed Work limits during capture and publication."""
    check_native_entry(checks.get("native_work_entry"))
    small = checks.get("small_window_work", {})
    for profile in (checks, small):
        check_work_entry(profile.get("work_entry"), fresh=True)
        check_work_entry(profile.get("work_reopen"))
    check_work_outputs(checks.get("work_outputs"))
    check_work_outputs(checks.get("queued_work_outputs"))
    check_work_outputs(small.get("work_outputs"), small=True)


def check_browser_clicks(browser, standard, *, require_settling=False):
    """Require verified local and HTTP actions plus both signed model transactions."""

    def duration(value):
        return type(value) in (int, float) and 0 < value < math.inf

    plugin = browser.get("plugin_clicks")
    steps = {
        "local_click",
        "local_screenshot",
        "repaired_screenshot",
        "chart_open",
        "ref_5d",
        "ref_1m",
        "select_5d",
        "stale_ref",
        "chart_read",
        "select_1m",
        "submit",
        "denied_click",
    }
    if require_settling:
        steps.update({"local_delayed", "local_busy"})
    if not (
        isinstance(plugin, dict)
        and (
            not require_settling
            or (
                plugin.get("local_update_once") is True
                and plugin.get("busy_refs_withheld") is True
            )
        )
        and plugin.get("passed") is True
        and "error" not in plugin
        and "failed_step" not in plugin
        and plugin.get("selections") == ["5D", "1M"]
        and plugin.get("stale_ref_rejected") is True
        and all(
            type(plugin.get(key)) is int and plugin[key] == 0
            for key in ("local_network_requests", "denied_site_requests")
        )
        and isinstance(plugin.get("screenshot_bytes"), list)
        and len(plugin["screenshot_bytes"]) == 2
        and all(
            type(size) is int and size > 8
            for size in plugin["screenshot_bytes"]
        )
        and isinstance(plugin.get("durations_ms"), dict)
        and all(duration(plugin["durations_ms"].get(step)) for step in steps)
    ):
        raise ValueError("Missing or invalid browser click measurements")
    for run in (browser, standard):
        click = run.get("model_click")
        phases = ("to_prompt_ms", "allow_to_submit_ms", "submit_to_answer_ms")
        if not (
            isinstance(click, dict)
            and click.get("click_receipt_verified") is True
            and type(click.get("click_count")) is int
            and click["click_count"] == 1
            and all(
                type(click.get(key)) is int and click[key] >= 3
                for key in ("tool_calls", "requests")
            )
            and all(duration(click.get(key)) for key in (*phases, "total_ms"))
            and sum(click[key] for key in phases) <= click["total_ms"] + 0.001
        ):
            raise ValueError("Missing or invalid signed model click receipt")


def check_work_boundaries(browser, helper, *, preset="Workspace essentials"):
    """Require a real visit before revocation and an identified native refusal."""
    check_browser_boundaries(browser, preset)
    denial = helper.get("denial", {})
    if not (
        helper.get("work_method") == "getCapabilities"
        and denial.get("method") == "getApp"
        and denial.get("app") == "Calculator"
        and denial.get("reason") in ("SESSION_LOCKED", "APP_ACCESS_DENIED")
        and type(denial.get("tool_calls")) is int
        and denial["tool_calls"] == 1
    ):
        raise ValueError(
            "Work needs verified website revocation and native refusal"
        )


def check_lts_edit(case, expected):
    """Validate all emitted sources, keeping accepted EOS outside the displayed count."""
    path = case.get("sources")
    control = case.get("task") == "read-rate"
    count = case.get("output_tokens")
    drafts = case.get("speculative_accepted")
    raw = case.get("engine_accepted")
    proposed = case.get("proposed")
    if not (
        case.get("exact_answer") is True
        and case.get("answer_sha256")
        == hashlib.sha256(expected.encode()).hexdigest()
        and re.fullmatch(r"evon-[0-9]{1,20}", case.get("engine_request_id", ""))
        and case.get("lookup_status") == "unsupported"
        and case.get("expert_routing_status") == "unavailable_gpu_resident"
        and isinstance(path, str)
        and type(count) is int
        and 0 < count == len(path) <= 112
        and set(path) <= set("TD")
        and type(drafts) is int
        and drafts == path.count("D")
        and type(raw) is int
        and type(proposed) is int
        and drafts <= raw <= min(proposed, drafts + 1)
        and (
            case.get("decode_mode") == "target_only"
            and drafts == raw == proposed == 0
            if control
            else case.get("decode_mode") == "target_plus_mtp" and drafts > 0
        )
    ):
        raise ValueError(
            "Invalid LTS first-edit answer, unexpected route or trace"
        )


def check_edit_routing(record, report):
    """Bind the optional profile's functional evidence to the shipped image."""
    tasks = ["read-edit", "read-rename", "read-rate"]
    cases = report.get("cases", [])
    if version(record["tag"])[:2] >= (0, 12):
        from file_edit_cases import file_cases

        engine = record.get("engine_release", {})
        if not (
            report.get("protocol") == "signed-first-edit-lts-v1"
            and report.get("image_sha256") == record["sha256"]
            and report.get("source") == record["source"]
            and report.get("tag") == record["tag"]
            and report.get("engine_tag") == engine["tag"]
            and report.get("options")
            == [
                "--context",
                "16384",
                "--slots",
                "1",
                "--max-tokens",
                "224",
                "--effort",
                "off",
                "--total-mib",
                "12288",
                "--gguf-release",
                engine["weights"],
            ]
            and [case.get("task") for case in cases] == tasks
            and len({case.get("engine_request_id") for case in cases})
            == len(tasks)
        ):
            raise ValueError(
                "First-edit checks need the same signed installer and LTS"
            )
        for case, (_, _, expected) in zip(cases, file_cases(), strict=True):
            check_lts_edit(case, expected)
        return
    if not (
        report.get("protocol") == "signed-first-edit-routing-v1"
        and report.get("image_sha256") == record["sha256"]
        and report.get("source") == record["source"]
        and report.get("tag") == record["tag"]
        and report.get("options", [])[-2:] == ["--agent-profile", "throughput"]
        and [case.get("task") for case in cases] == tasks
    ):
        raise ValueError(
            "First-edit checks need the same signed installer and profile"
        )
    for case in cases:
        count = case.get("output_tokens")
        accepted = case.get("speculative_accepted")
        if not (
            case.get("exact_answer") is True
            and type(count) is int
            and count > 0
            and type(accepted) is int
            and 0 <= accepted <= count
            and (accepted > 0) == (case["task"] != "read-rate")
            and len(case.get("recent_sources", "")) == min(count, 64)
            and set(case["recent_sources"]) <= set("TDCHLF")
            and type(case.get("expert_rows")) is int
            and 0 <= case["expert_rows"] <= min(count, 64)
            and (
                set(case["recent_sources"]) == {"T"}
                if case["task"] == "read-rate"
                else "D" in case["recent_sources"] and case["expert_rows"] > 0
            )
            and re.fullmatch(r"[a-f0-9]{64}", case.get("answer_sha256", ""))
        ):
            raise ValueError(
                "Invalid signed first-edit answer, routing or trace"
            )


def check_selfcheck(report):
    """Require both live outcomes and an honest scope on an endpoint-only check."""
    rows = report.get("checks", {})
    if not (
        report.get("schema") == "evoninfer.selfcheck.v1"
        and report.get("mode") == "verify"
        and report.get("status") == "partial"
        and rows.get("Streaming answer") == rows.get("Agent tools") == "pass"
        and rows.get("Model integrity") == "skipped"
        and report.get("tool_requests") == 2
        and report.get("export_matches_history") is True
    ):
        raise ValueError("Invalid signed self-check or local export")


def check_weights(root, record, article):
    """Bind the opt-in IQ1 pair, memory budget and rollback to the signed image."""
    folder = f"/assets/releases/{record['tag']}/"
    weights, metal = [
        json.loads((root / "website/public" / folder[1:] / file).read_bytes())
        for file in ("weights.json", "metal-smoke.json")
    ]
    for item, name in ((weights, "weights.json"), (metal, "metal-smoke.json")):
        if (
            item["tag"] != record["tag"]
            or item["source"] != record["source"]
            or item["image_sha256"] != record["sha256"]
            or folder + name not in article
        ):
            raise ValueError("Unbound signed Mac model check")
    catalog = json.loads(
        (root / "src/evoninfer/data/weights-catalog.json").read_bytes()
    )["catalog"]
    entry = next(w for w in catalog["weights"] if w["id"] == "iq1-research-v1")
    if not (
        all(weights[k] == entry[k] for k in ("revision", "files", "delta"))
        and weights["host"]["ram_bytes"] == metal["ram_bytes"] == 96 << 30
        and weights["host"]["chip"] == metal["gpu"] == "Apple M2 Max"
        and metal["engine_budget"] == 12 << 30
        and metal["agent"] == "Verified tool, status and receipt"
        and "MemoryLake-Agent-IQ1" in article
        and folder + "iq1.png" in article
        and (root / "website/public" / folder[1:] / "iq1.png").is_file()
        and weights["simulated_ram_bytes"] == 16 << 30
        and metal["context"] == 32768
        and metal["answer"] == "42"
        and metal["tool_requests"] == 2
    ):
        raise ValueError("Incorrect signed model or Mac qualification inputs")
    for key, context, model in (
        ("mock", 16384, entry["id"]),
        ("native_restart", 32768, entry["id"]),
        ("rollback", 16384, "original"),
    ):
        run = weights[key]
        if not (
            run["context"] == context
            and run["weights"] == model
            and run["stream"] == "42"
            and run["agent"] == "Verified tool, status and receipt"
            and run["tool_requests"] == 2
            and 0 < run["peak_resident_bytes"] <= run["limit_bytes"] == 12 << 30
        ):
            raise ValueError(f"Failed signed IQ1 check for {key}")


def local(root, record, home, article):
    """Validate measured artifact identity, local bytes, and screenshots visible to readers."""
    if version(record["tag"])[:2] >= (0, 12):
        from site_engine import check_pages

        check_pages(record, home, article)
    check_gallery(root, record, home, article)


def check_gallery(root, record, home, article):
    """Check one installer's frozen screenshots, traces and links against its receipt."""
    tag = record["tag"]
    lts_client = version(tag)[:2] >= (0, 12)
    if not enabled(tag):
        return
    public = root / "website/public"
    folder = f"/assets/releases/{tag}/"
    receipt = json.loads((public / folder[1:] / "capture.json").read_bytes())
    if any(
        receipt.get(k) != v
        for k, v in (
            ("tag", tag),
            ("source", record["source"]),
            ("dmg_sha256", record["sha256"]),
        )
    ):
        raise ValueError(
            "Release screenshots belong to a different signed installer"
        )
    checks = receipt["checks"]
    readiness_required = lts_client and (
        version(tag)[:3] > (0, 12, 0) or int(receipt.get("build") or 0) >= 33
    )
    if readiness_required:
        check_work_latency(checks)
    if version(tag) >= version("v0.10.3"):
        from ui_audit import validate_review

        previous = max(
            (
                p
                for p in (public / "assets/releases").glob("v*")
                if version(p.name) < version(tag)
            ),
            key=lambda p: version(p.name),
        )
        validate_review(
            receipt, json.loads((previous / "capture.json").read_bytes())
        )
    if tag == "v0.9.0":
        check_weights(root, record, article)
    if tag == "v0.5.0":
        paged = checks.get("paged_work", {})
        check_paged_work(paged)
        greeting, file_read = paged["turn_seconds"]
        peak = paged["peak_resident_bytes"] / (1 << 30)
        for claim in (
            f"{greeting:.0f} seconds to answer a greeting",
            f"{file_read:.0f} seconds to read a file",
            f"Peak resident memory reached {peak:.2f} GiB",
        ):
            if claim not in article:
                raise ValueError(
                    f"Stale disk-backed Work measurement in {tag} article: {claim}"
                )
    if version(tag) >= version("v0.6.0"):
        check_selfcheck(checks.get("selfcheck", {}))
        if f'src="{folder}selfcheck.png"' not in home:
            raise ValueError(
                "Homepage must show the signed self-check screenshot"
            )
    if version(tag) >= version("v0.5.0"):
        routing = folder + "edit-routing.json"
        report = json.loads((public / routing[1:]).read_bytes())
        check_edit_routing(record, report)
        if version(tag) > version("v0.5.0") and (
            not receipt.get("build") or receipt["build"] != report.get("build")
        ):
            raise ValueError(
                "The client and first-edit checks must identify the same build"
            )
        if f'href="{routing}"' not in article:
            raise ValueError(
                "Link the signed first-edit checks in the release article"
            )
    if version(tag) >= version("v0.3.1"):
        small = checks.get("small_window_work", {})
        calls = small.get("calls", [])
        if not (
            small.get("context") == 8192
            and small.get("maximum_output") == 4096
            and small.get("dflash") is False
            and small.get("preset") == "Workspace essentials"
            and small.get("answered_greeting") is True
            and small.get("verified_workspace_file") is True
            and len(calls) >= 3
            and any(c.get("finish") == "tool_calls" for c in calls)
            and all(
                c["status"] == 200
                and 0 < c["input_tokens"]
                and 0 < c["output_tokens"]
                and c["input_tokens"] + c["output_tokens"] <= 8192
                for c in calls
            )
        ):
            raise ValueError(
                "The signed client must complete a greeting and file tool round trip at 8K without DFlash2"
            )
    if version(tag) >= version("v0.4.0"):
        browser = small.get("work_browser", {})
        helper = small.get("computer_use", {})
        if not (
            browser.get("preset")
            == (
                "Browser"
                if version(tag) == version("v0.4.0")
                else "Workspace essentials"
            )
            and browser.get("origin_approved") is True
            and browser.get("form_submissions") == 1
            and browser.get("receipt_verified") is True
            and (
                (
                    helper.get("identifier")
                    == "com.deepseek.harness.computer-use"
                    and helper.get("original_signature_verified") is True
                )
                if version(tag) <= version("v0.5.0")
                else (
                    helper.get("identifier")
                    == "app.evoninfer.studio.computer-use"
                    and helper.get("signing_team_verified") is True
                )
            )
            and helper.get("components_running") == 3
            and (
                version(tag) == version("v0.4.0")
                or helper.get("work_method") == "getCapabilities"
            )
            and all(
                type(helper.get(key)) is bool
                for key in ("accessibility_granted", "screen_recording_granted")
            )
        ):
            raise ValueError(
                "Missing signed Work browser or Computer Use qualification"
            )
        if version(tag) >= version("v0.5.0"):
            check_work_boundaries(browser, helper)
            standard = checks.get("standard_browser", {})
            if lts_client:
                check_browser_clicks(
                    browser, standard, require_settling=readiness_required
                )
            if version(tag) > version("v0.5.0") and any(
                result.get("default_site_policy") != "all"
                or result.get("tested_site_policy") != "ask"
                for result in (browser, standard)
            ):
                raise ValueError(
                    "Verify All websites and Ask first in both Work profiles"
                )
            check_work_boundaries(
                standard,
                checks.get("standard_computer_use", {}),
                preset="Standard mode",
            )
            if (
                standard.get("context") != 65536
                or standard.get("dflash") is not (not lts_client)
                or (
                    lts_client
                    and (
                        standard.get("slots") != 1
                        or standard.get("engine_version")
                        != record["engine_release"]["tag"]
                        or standard.get("weight_release")
                        != record["engine_release"]["weights"]
                    )
                )
            ):
                raise ValueError(
                    "Standard browser qualification needs 64K and the matching release profile"
                )
    if (
        not checks["before_restart"]
        or not checks["after_restart"]
        or checks["before_restart"] == checks["after_restart"]
        or not checks["workspace_file_verified"]
        or checks["usage_keys_seen"] != 2
    ):
        raise ValueError(
            "Shipping client must pass the workspace, restart and per-key checks"
        )
    if version(tag) >= version("v0.7.0"):
        first = checks.get("first_run") or {}
        if not (
            first.get("scenario") == "Read a codebase"
            and first.get("context") == 32768
            and first.get("reference_visible") is (not lts_client)
            and (
                not lts_client
                or first.get("weight_release")
                == record["engine_release"]["weights"]
            )
            and first.get("ready") is True
            and first.get("server_started") is False
        ):
            raise ValueError(
                "Missing signed first-run task selection or readiness"
            )
    extra = layout_roles(tag)
    if set(receipt["images"]) != {*ROLES, "usage-mobile", *extra}:
        raise ValueError(
            f"The signed {tag} gallery is missing a required view or has an extra image"
        )
    if extra:
        if not {"setup", "settings"} <= checks.keys():
            raise ValueError(
                "The signed gallery lacks its setup and settings measurements"
            )
        # The immutable 0.2.1 gallery predates the additional row measurements.
        check_setup(checks["setup"], legacy_capture=tag == "v0.2.1")
        if tag != "v0.2.1":
            if "setup_unchecked" not in checks:
                raise ValueError(
                    "Signed release is missing its unchecked DFlash2 measurement"
                )
            check_unchecked_setup(
                checks["setup_unchecked"], draft_enabled=not lts_client
            )
        check_settings(checks["settings"])
    digests = set()
    for role in receipt["images"]:
        url = f"{folder}{role}.png"
        raw = (public / url[1:]).read_bytes()
        info = receipt["images"][role]
        sha = hashlib.sha256(raw).hexdigest()
        if (
            not raw.startswith(b"\x89PNG\r\n\x1a\n")
            or sha != info["sha256"]
            or struct.unpack(">II", raw[16:24])
            != (info["width"], info["height"])
            or info["width"] < (320 if role == "usage-mobile" else 600)
            or info["height"] < 600
            or sha in digests
        ):
            raise ValueError(
                f"Invalid, stale or duplicate release screenshot: {role}"
            )
        digests.add(sha)
        if role in extra:
            if (
                version(tag) >= version("v0.5.0")
                and role in ("browser", "computer-use")
                and f'src="{url}"' not in home
            ):
                raise ValueError(
                    f"Homepage must show the signed {role} screenshot"
                )
            if f'src="{url}"' not in article:
                raise ValueError(f"The release article must show {tag} {role}")
            if role == "setup" and info["width"] != checks["setup"]["viewport"]:
                raise ValueError(
                    "The captured setup viewport differs from its measurement"
                )
            continue
        if role == "usage-mobile":
            if f'srcset="{url}"' not in home:
                raise ValueError(
                    "Homepage lacks the signed mobile Usage screenshot"
                )
            continue
        if f'src="{url}"' not in home or f'src="{url}"' not in article:
            raise ValueError(
                f"Homepage and release article must show {tag} {role}"
            )
    readme_matches((root / "README.md").read_text(), tag, record["image"])


def client_synced(source, commit):
    """Reject a website-only deployment that would leave desktop changes unshipped."""
    if source == SIGNED_SOURCE:
        source = BASE_COMMIT
    changed = subprocess.check_output(
        ["git", "diff", "--name-only", source, commit, "--", *CLIENT_PATHS],
        cwd=ROOT,
        text=True,
    ).splitlines()
    if changed:
        raise ValueError(
            "Publish the updated signed client before deploying this revision: "
            + ", ".join(changed[:5])
        )


def github(record, repo, release, fetch_file, *, draft=False):
    """Read the real default branch, release status, download and screenshots."""
    tag = record["tag"]
    if release["tag_name"] != tag or bool(release["draft"]) != draft:
        raise ValueError(
            "GitHub release publication state differs from the site"
        )
    if not enabled(tag):
        return
    if version(tag)[3] and release["prerelease"]:
        raise ValueError(
            "The stable Mac release is marked as a prerelease on GitHub"
        )
    readme = fetch_file("README.md", repo["default_branch"])
    readme_matches(
        base64.b64decode(readme["content"]).decode(), tag, record["image"]
    )
    for role in (*ROLES, "usage-mobile", *layout_roles(tag)):
        path = f"/assets/releases/{tag}/{role}.png"
        if role in featured_roles(tag) and not re.search(
            r"!\[[^\]]+\]\(" + re.escape(ORIGIN + path) + r"\)",
            release.get("body") or "",
        ):
            raise ValueError(f"GitHub release lacks its {role} screenshot")
        raw = (ROOT / "website/public" / path[1:]).read_bytes()
        # GitHub can omit content for large images, but always returns the blob ID.
        blob_sha = hashlib.sha1(f"blob {len(raw)}\0".encode() + raw).hexdigest()
        if (
            fetch_file("website/public" + path, repo["default_branch"])["sha"]
            != blob_sha
        ):
            raise ValueError(
                f"GitHub default branch has a different {role} screenshot"
            )


def main():
    """Run the local release gate independently from publication."""
    from site_evidence import current_release

    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    record = current_release()
    tag = record["tag"]
    public = ROOT / "website/public"
    local(
        ROOT,
        record,
        (public / "index.html").read_text(),
        (public / f"blog/releases/{tag}/index.html").read_text(),
    )
    print(f"Checked published surfaces for {tag}")


if __name__ == "__main__":
    main()
