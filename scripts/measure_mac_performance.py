"""Owner-only collection on one physical Mac, never invoked by a CI job."""

import argparse
import json
import plistlib
import subprocess
import tempfile
import time
from contextlib import nullcontext
from functools import partial
from pathlib import Path

import httpx
import mac_pair
from agent_32k_cases import KINDS
from check_agent_32k import require
from ci_cases import ask, continuation, primer, run_case
from ci_performance_report import PROFILE, WEIGHTS, grade
from measure_release_site import mounted, serving, utc
from release_qualification import sha256, version
from site_evidence import current_release


def measure(conn, data, save, modes=("cold", "warm")):
    """Prime one process, then keep each complete conversation on it."""
    runtime_data = data
    if modes == ("warm",):
        runtime_data = data["warm_runtime"] = {}

    def diagnostics():
        info = conn.request("/nano/diagnostics", timeout=30)
        runtime_data["profile"] = {
            k: info["engine_profile"][k] for k in PROFILE
        }
        require(runtime_data["profile"] == PROFILE, "Unexpected active profile")
        runtime_data["guard"] = {
            k: info["memory_guard"][k]
            for k in ("limit_bytes", "peak_bytes", "blocked")
        }
        require(
            info["runtime_id"] and not runtime_data["guard"]["blocked"],
            "Invalid runtime or memory pressure",
        )
        return info["runtime_id"]

    runtime = diagnostics()
    runtime_data["runtime_id"] = runtime
    url, key = conn.credentials()
    with httpx.Client(
        base_url=url.removesuffix("/v1"),
        headers={"Authorization": "Bearer " + key, "X-Evoninfer-Trace": "on"},
        timeout=600,
        trust_env=False,
    ) as client:
        row = runtime_data["primer"] = {}
        text, parts = ask(client, primer(), row)
        row.update(text=text, parts=parts)
        runtime_data["primer_finished"] = time.monotonic()
        save()
        for mode in modes:
            run = (
                run_case
                if mode == "cold"
                else partial(continuation, tag=data["tag"])
            )
            data[mode] = []
            for kind in KINDS:
                case = dict(
                    kind=kind, calls=[], request_started=time.monotonic()
                )
                data[mode].append(case)
                run(client, case, save)
                require(
                    diagnostics() == runtime,
                    "Engine restarted during measurement",
                )
                save()


def collect(record, role, image, weights, output, *, engine=None):
    """Preserve a new attempt locally, including partial streams and failures."""
    probe = subprocess.check_output(
        ["/bin/sh", mac_pair.PROBE, role], text=True, timeout=25
    )
    data = dict(
        schema=1,
        host=mac_pair.parse(role, probe.splitlines(), []),
        virtual_mac=False,
        tag=record["tag"],
        source=record["source"],
        sha256=sha256(image),
        measured_at=utc(),
    )
    require(data["sha256"] == record["sha256"], "Wrong disk image")
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("x") as file:
        json.dump(data, file)

    def save():
        output.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n")

    try:
        data["weights"] = {name: sha256(weights / name) for name in WEIGHTS}
        require(data["weights"] == WEIGHTS, "Wrong IQ1 shards")
        options = [
            "--gguf",
            str(weights),
            "--gguf-release",
            PROFILE["weight_release"],
            "--context",
            "32768",
            "--max-tokens",
            "4096",
            "--slots",
            "1",
            "--total-mib",
            "12288",
            "--no-draft",
        ]
        with (
            tempfile.TemporaryDirectory() as volume,
            (
                nullcontext(engine) if engine else mounted(image, Path(volume))
            ) as engine,
        ):
            info = plistlib.loads(
                (engine.parents[1] / "Info.plist").read_bytes()
            )
            require(
                info.get("EvonSourceCommit") == record["source"]
                and "v" + info["CFBundleShortVersionString"] == record["tag"],
                "Signed client identity mismatch",
            )
            # A new user key does not isolate the LTS system/tool checkpoint.
            # Start a second process with an empty cache for the 1K suite.
            groups = (
                (("cold",), ("warm",))
                if version(data["tag"])[:2] >= (0, 12)
                else (("cold", "warm"),)
            )
            for modes in groups:
                with (
                    tempfile.TemporaryDirectory() as tmp,
                    serving(engine, weights, Path(tmp), options) as conn,
                ):
                    measure(conn, data, save, modes)
        data["completed_at"] = utc()
        grade(record, role, data)
    except BaseException as exc:
        data["error"] = type(exc).__name__
        raise
    finally:
        save()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--role", choices=mac_pair.HOSTS, required=True)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--weights", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    collect(
        current_release(),
        args.role,
        args.image.resolve(),
        args.weights.resolve(),
        args.output,
    )
