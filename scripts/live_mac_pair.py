"""Run a fixed installed measurement locally and over the restricted LAN key."""

import json
import subprocess
import sys
from pathlib import Path

import mac_pair
from check_agent_32k import require
from ci_performance_report import ROOT, WEIGHTS, sha256

M1 = "m1-pro-16"
M2 = "m2-max-96"
MANIFEST = "13c16f4596ec87be6103e43d623a7ee2ec5601834718dd9417ecc42c16dba5c8"


def remote(action, path=None, *, timeout=1800):
    """Use only fixed IQ1 operations with host verification and binary stdin."""
    cmd = mac_pair.command(M1, [], mac_pair.PIN)
    cmd[-1] = action
    with (path or Path("/dev/null")).open("rb") as stream:
        result = subprocess.run(
            cmd,
            stdin=stream,
            stdout=subprocess.PIPE,
            timeout=timeout,
            check=True,
        )
    return result.stdout.decode().splitlines()


def stage(weights, known):
    """Transfer only missing, preapproved shards to the dedicated test cache."""
    for (name, digest), action in zip(
        {**WEIGHTS, "evon-iq1.json": MANIFEST}.items(),
        ("first", "second", "manifest"),
        strict=True,
    ):
        if digest not in known:
            file = weights / name
            require(sha256(file) == digest, "Weight mismatch")
            require(
                remote("iq1-" + action, file) == [digest], "Transfer failed"
            )


def measure_pair(record, folder, root):
    """Never substitute a simulated host when the physical device is unavailable."""
    weights = root / "iq1-research-v1"
    image = root / record["image"]
    require(sha256(image) == record["sha256"], "Stage the exact reviewed image")
    enrolled = root / "m1-enrolled"
    try:
        known = remote("iq1-info", timeout=180)
        require(known and known[0] == "live-v1", "Unexpected response")
        enrolled.touch()
    except (OSError, ValueError, subprocess.SubprocessError):
        known = None
        if not enrolled.exists():
            print("M1 Pro collector pending installation", flush=True)
    for role in (M2, M1):
        if role == M1 and not enrolled.exists():
            continue
        output = folder / (role + ".json")
        try:
            if role == M2:
                subprocess.run(
                    [
                        sys.executable,
                        "-B",
                        root / "guard.py",
                        sys.executable,
                        "-B",
                        ROOT / "scripts/measure_mac_performance.py",
                        "--role",
                        role,
                        "--image",
                        image,
                        "--weights",
                        weights,
                        "--output",
                        output,
                    ],
                    check=True,
                    cwd=ROOT,
                )
            else:
                require(known is not None, "M1 Pro offline")
                stage(weights, known)
                lines = remote(
                    "iq1 {sha256} {source} {tag}".format(**record), image
                )
                mac_pair.parse(role, lines[:-1], mac_pair.CHECKS[:4])
                with output.open("x") as file:
                    file.write(lines[-1])
            yield role, json.loads(output.read_bytes())
        except (
            OSError,
            ValueError,
            IndexError,
            subprocess.SubprocessError,
        ) as exc:
            print(role, type(exc).__name__, flush=True)
            yield role, None
