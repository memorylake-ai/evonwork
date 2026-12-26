"""Verify a GitHub release asset on a local Apple silicon Mac before promotion."""

import os
import platform
import plistlib
import subprocess
import sys
import tempfile
from pathlib import Path

from release_qualification import sha256
from release_surfaces import ROOT, client_synced


def verify(record, publisher):
    """Fetch the actual hosted bytes and check the tagged runtime from a clean home."""
    if sys.platform != "darwin" or platform.machine() != "arm64":
        raise RuntimeError(
            "Local installer verification requires an Apple silicon Mac"
        )
    source = record["source"]
    client_synced(source, "HEAD")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        image = root / record["image"]
        volume = root / "volume"
        volume.mkdir()
        subprocess.run(
            [
                "gh",
                "release",
                "download",
                record["tag"],
                "--repo",
                publisher,
                "--pattern",
                image.name,
                "--dir",
                root,
            ],
            check=True,
        )
        if sha256(image) != record["sha256"]:
            raise ValueError(
                "Downloaded GitHub image differs from the qualified DMG"
            )
        # Keep the verification scripts at the signing revision. Never copy
        # credentials or the developer Python installation into the runtime.
        checkout = root / "source"
        subprocess.run(
            [
                "git",
                "clone",
                "--quiet",
                "--shared",
                "--no-checkout",
                ROOT,
                checkout,
            ],
            check=True,
        )
        subprocess.run(
            ["git", "checkout", "--quiet", "--detach", source],
            cwd=checkout,
            check=True,
        )
        home = root / "home"
        home.mkdir()
        env = dict(
            HOME=str(home),
            TMPDIR=str(root),
            PATH="/usr/bin:/bin:/usr/sbin:/sbin",
            LC_ALL="en_US.UTF-8",
            PYTHONDONTWRITEBYTECODE="1",
        )

        def run(*args):
            subprocess.run(args, cwd=checkout, env=env, check=True, timeout=300)

        run("codesign", "--verify", "--strict", image)
        run("xcrun", "stapler", "validate", image)
        run(
            "spctl",
            "--assess",
            "--type",
            "open",
            "--context",
            "context:primary-signature",
            "--verbose=4",
            image,
        )
        run(
            "hdiutil",
            "attach",
            "-readonly",
            "-nobrowse",
            "-mountpoint",
            volume,
            image,
        )
        try:
            app = volume / "EvonWork.app"
            info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
            if (
                os.readlink(volume / "Applications") != "/Applications"
                or info.get("CFBundleIdentifier") != "app.evoninfer.studio"
                or info.get("EvonSourceCommit") != source
                or "v" + info.get("CFBundleShortVersionString", "")
                != record["tag"]
            ):
                raise ValueError(
                    "Unexpected installer identity or Applications link"
                )
            run("codesign", "--verify", "--deep", "--strict", app)
            run("spctl", "--assess", "--type", "execute", "--verbose=4", app)
            run(
                "python3",
                "scripts/check_desktop_runtime.py",
                app / "Contents/Resources",
            )
            run("python3", "scripts/check_update_bundle.py", app)
        finally:
            run("hdiutil", "detach", volume)
    return dict(
        method="local-macos-arm64-v1",
        source=source,
        installer_sha256=record["sha256"],
        checks=[
            "github-asset",
            "signature",
            "staple",
            "gatekeeper",
            "identity",
            "runtime",
            "updater",
        ],
    )
