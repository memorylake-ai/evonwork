"""Owner-only BFCL first calls against a verified, mounted EvonWork installer."""

import os
import plistlib
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import mac_pair
import screen_split_catalogs
import tool_accuracy
import tool_qualification
from agent_32k_cases import fingerprint
from check_agent_32k import require
from ci_performance_report import PROFILE, WEIGHTS
from measure_mac_performance import check_idle
from measure_release_site import serving
from perf_journal import load, save, sha

from evoninfer import hardware
from evoninfer.engine import lts


def first_call(conn, key, body):
    """Send one request. Never retry, invoke a tool or send a reference answer."""
    payload = dict(body, stream=False)
    row = dict(
        id=key,
        fixture_sha256=fingerprint(body),
        input_sha256=fingerprint(payload),
    )
    start = time.monotonic()
    try:
        response = conn.request(
            "/v1/chat/completions", "POST", payload, timeout=120
        )
        (choice,) = response["choices"]
        message = choice["message"]
        row.update(
            finish=choice["finish_reason"],
            tool_calls=message.get("tool_calls", []),
            usage=response.get("usage"),
            content=message.get("content"),
        )
        if message.get("function_call") is not None:
            row["legacy_call"] = message["function_call"]
            row["error"] = "legacy-call"
    except (
        ConnectionError,
        OSError,
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
    ) as exc:
        row["error"] = type(exc).__name__
    row["wall_s"] = time.monotonic() - start
    return row


def abstention(row):
    """Report attempted actions even if the model also returned an error."""
    if (
        row.get("tool_calls")
        or "legacy_call" in row
        or row.get("finish") in ("function_call", "tool_calls")
    ):
        return "unwanted"
    if (
        "error" in row
        or row.get("finish") != "stop"
        or not isinstance(row.get("content"), str)
        or not row["content"].strip()
    ):
        return "incomplete"
    return "pass"


def measure(conn, data, expected, negatives, persist):
    """Continue both independent cohorts after misses and retain each result."""
    for key, body, answer in expected:
        row = first_call(conn, key, body)
        row["reason"] = tool_accuracy.verdict(row, answer)
        data["tools"].append(row)
        persist()
    data["score"] = tool_qualification.score(data["tools"], expected)
    for key, body in negatives:
        row = first_call(conn, key, body)
        row["reason"] = abstention(row)
        data["negatives"].append(row)
        persist()


def collect(output):
    """Verify signed identity and join separate same-host cold cases for regrading."""
    check_idle()
    engine = Path(os.environ["EVON_BUNDLE"]).resolve()
    image = Path(os.environ["EVON_IMAGE"]).resolve()
    weights = Path(os.environ["EVON_WEIGHTS"]).resolve()
    performance = Path(os.environ["EVON_PERFORMANCE"])
    evidence = load(performance)
    host = hardware.identity()
    role = evidence["host"]["role"]
    images = plistlib.loads(
        subprocess.check_output(["hdiutil", "info", "-plist"])
    )["images"]
    require(
        any(
            Path(disk["image-path"]).resolve() == image
            and any(
                v.get("mount-point")
                and Path(v["mount-point"]).resolve() == engine.parents[3]
                for v in disk.get("system-entities", [])
            )
            for disk in images
            if disk.get("image-path")
        ),
        "The app is not mounted from this disk image",
    )
    subprocess.run(
        [
            "codesign",
            "--verify",
            "--strict",
            "--deep",
            "-R",
            '=anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio"',
            engine.parents[2],
        ],
        check=True,
    )
    info = plistlib.loads((engine.parents[1] / "Info.plist").read_bytes())
    binary = engine / "libexec/evonmaxinfer"
    release = load(binary / "release.json")
    identity = dict(
        tag="v" + info["CFBundleShortVersionString"],
        source=info["EvonSourceCommit"],
        sha256=sha(image),
    )
    probe = subprocess.check_output(
        ["/bin/sh", mac_pair.PROBE, role], text=True
    )
    require(
        mac_pair.parse(role, probe.splitlines(), []) == evidence["host"]
        and evidence["virtual_mac"] is False
        and all(evidence[k] == v for k, v in identity.items()),
        "Different Mac or installer",
    )
    require(
        sha(Path(os.environ["EVON_UPSTREAM"]))
        == release["upstream_sha256"]
        == lts.BINARY_SHA
        and sha(binary / lts.MANIFEST) == lts.MANIFEST_SHA
        and release["tag"] == lts.TAG,
        "Unexpected LTS",
    )
    require(
        all(sha(weights / name) == digest for name, digest in WEIGHTS.items()),
        "Unexpected shards",
    )
    if evidence.get("cold"):
        require(
            evidence["weights"] == WEIGHTS
            and evidence["profile"] == PROFILE
            and not evidence["guard"]["blocked"]
            and evidence["guard"]["peak_bytes"]
            <= evidence["guard"]["limit_bytes"]
            == 12 << 30,
            "Mismatched 32K evidence",
        )
    expected = tool_accuracy.cohort()
    negatives = list(screen_split_catalogs.negatives())
    data = dict(
        name=role,
        host=host,
        options={},
        installer=identity,
        performance_sha256=sha(performance),
        long=evidence.get("cold", []),
        startup={},
        tools=[],
        negatives=[],
    )

    def persist():
        save(output, data)

    persist()
    options = [
        "--context",
        "32768",
        "--max-tokens",
        "4096",
        "--slots",
        "1",
        "--total-mib",
        "12288",
    ]
    try:
        with (
            tempfile.TemporaryDirectory() as tmp,
            serving(
                engine, weights, Path(tmp), options, startup=data["startup"]
            ) as conn,
        ):
            before = conn.request("/nano/diagnostics", timeout=30)
            profile = before["engine_profile"]
            active = {
                k: profile[k]
                for k in (
                    *PROFILE,
                    "engine_provider",
                    "engine_version",
                    "gguf_variant",
                )
            }
            require(
                all(active[k] == v for k, v in PROFILE.items())
                and active["engine_version"] == lts.TAG
                and active["engine_provider"] == "evonmaxinfer"
                and not before["memory_guard"]["blocked"],
                "Wrong runtime",
            )
            data["startup"].update(active=active, status="pass")
            data["runtime_id"] = before["runtime_id"]
            persist()
            measure(conn, data, expected, negatives, persist)
            after = conn.request("/nano/diagnostics", timeout=30)
            require(
                after["runtime_id"] == data["runtime_id"]
                and data["runtime_id"],
                "Worker restarted",
            )
            data["guard"] = {
                k: after["memory_guard"][k]
                for k in ("blocked", "limit_bytes", "peak_bytes")
            }
    except BaseException as exc:
        data["error"] = type(exc).__name__
        raise
    finally:
        persist()


if __name__ == "__main__":
    collect(Path(sys.argv[1]))
