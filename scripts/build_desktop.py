"""Build and verify the standalone Apple silicon client and its disk image."""

import argparse
import atexit
import hashlib
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import desktop_updates
import sign_desktop
from desktop_download import digest

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
NAME = "EvonWork"
VERSION = "0.12.0"
HOST = sign_desktop.HOST


def verify_host(resources, expected):
    """Reject stale Tauri output before running or sealing the app."""
    host = resources / HOST
    if (
        host.is_symlink()
        or not host.is_file()
        or not os.access(host, os.X_OK)
        or digest(host) != expected
        or os.path.lexists(resources / "client-runtime")
    ):
        raise ValueError(
            "Expected the locked Rust host without client-runtime."
        )


def install_cli(resources, expected):
    """Install relocatable commands after Tauri and LTS resources are together."""
    verify_host(resources, expected)
    engine = resources / "local-engine"
    manifest = engine / "SHA256SUMS"
    if engine.is_symlink() or manifest.is_symlink() or not manifest.is_file():
        raise ValueError("Invalid desktop CLI staging directory")
    for name in sign_desktop.CLI_NAMES:
        (engine / name).symlink_to(f"../{HOST}")
    with manifest.open("a") as out:
        for name in sign_desktop.CLI_NAMES:
            out.write(f"{expected}  {name}\n")
    sign_desktop.verify_cli(resources)


def stage_host(resources, run, *, distribution):
    """Only replace the native entry point after its independent core check."""
    core = DESKTOP / "core"
    target = core / "target"
    run(
        [
            "cargo",
            "build",
            "--locked",
            "--release",
            "--bin",
            HOST,
            "--target-dir",
            target,
            *(["--features", "packaged-updates"] if distribution else []),
        ],
        cwd=core,
    )
    binary = target / "release" / HOST
    if binary.is_symlink() or not binary.is_file():
        raise ValueError("Missing Rust client host.")
    expected = digest(binary)
    with tempfile.TemporaryDirectory(dir=resources) as tmp:
        stage = Path(tmp)
        host = stage / HOST
        shutil.copy(binary, host)
        verify_host(stage, expected)
        # The LTS binary is mounted separately after Tauri assembles the app.
        # The full selftest remains mandatory there and after signing.
        run(
            [
                "/usr/bin/env",
                "-i",
                f"HOME={tmp}",
                f"TMPDIR={tmp}",
                "PATH=",
                host,
                "core-selftest",
            ]
        )
        os.replace(host, resources / HOST)
    return expected


def bundle_engine(work, env, run, *, distribution):
    """Always package and recheck the audited LTS before Developer ID signing."""
    sys.path.insert(0, str(ROOT / "src"))
    from evoninfer.engine import lts

    run([sys.executable, ROOT / "scripts/bundle_setup_engine.py", work, work])
    binary = work / "local-engine/libexec/evonmaxinfer" / lts.BINARY
    if (
        binary.is_symlink()
        or not binary.is_file()
        or digest(binary) != lts.BINARY_SHA
        or not os.access(binary, os.X_OK)
    ):
        raise ValueError("Staged engine differs from the reviewed LTS.")


def main():
    """Assemble the local client from the locked Python, npm and Rust graphs."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host-only", action="store_true")
    parser.add_argument(
        "--developer-id",
        help="Developer ID Application certificate hash, full name or auto",
    )
    parser.add_argument(
        "--notary-profile", help="Name of a stored notarytool keychain profile"
    )
    parser.add_argument(
        "--notary-keychain",
        type=Path,
        help="Keychain file containing the notarytool profile",
    )
    args = parser.parse_args()
    if (
        bool(args.developer_id) != bool(args.notary_profile)
        or args.host_only
        and args.developer_id
    ):
        parser.error(
            "The distribution build requires both --developer-id and --notary-profile"
        )

    if platform.system() != "Darwin" or platform.machine() != "arm64":
        parser.exit(
            2, "The distributed client currently targets macOS arm64.\n"
        )
    identity = (
        sign_desktop.select_identity(args.developer_id)
        if args.developer_id
        else None
    )
    work = ROOT / ".build/desktop"
    work.mkdir(parents=True, exist_ok=True)
    resources = DESKTOP / "src-tauri/resources"
    resources.mkdir(exist_ok=True)
    env = {
        **os.environ,
        "PATH": os.environ["PATH"]
        + os.pathsep
        + str(Path.home() / ".cargo/bin"),
    }

    def run(cmd, cwd=ROOT):
        subprocess.run([str(i) for i in cmd], cwd=cwd, env=env, check=True)

    kit = None
    if identity:
        from ui_gate import require_pass

        require_pass()
        kit = desktop_updates.sdk(work)
        atexit.register(shutil.rmtree, kit, ignore_errors=True)
        env["EVONWORK_SPARKLE_DIR"] = str(kit)

    expected_host = stage_host(resources, run, distribution=bool(identity))
    if args.host_only:
        return
    import bundle_bot_runtime
    import bundle_office

    bundle_bot_runtime.bundle(work)
    bundle_engine(work, env, run, distribution=bool(identity))
    run([sys.executable, ROOT / "scripts/desktop_licenses.py"])
    run(["npm", "ci", "--no-audit", "--no-fund"], DESKTOP)
    run(
        [
            DESKTOP / "node_modules/.bin/tauri",
            "build",
            "--bundles",
            "app",
            "--",
            "--locked",
        ],
        DESKTOP,
    )
    source = DESKTOP / "src-tauri/target/release/bundle/macos" / (NAME + ".app")
    dist = ROOT / "dist"
    if identity:
        dist /= "distribution"
    dist.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dist) as tmp:
        stage = Path(tmp)
        volume = stage / "volume"
        volume.mkdir()
        app = volume / source.name
        run(["/usr/bin/ditto", source, app])
        # Developer ID signing will change Mach-O bytes. Check before sealing.
        verify_host(app / "Contents/Resources", expected_host)
        run(
            [
                "/usr/bin/ditto",
                work / "harness",
                app / "Contents/Resources/harness",
            ]
        )
        # Copy the complete runtime tree with its native permissions and links.
        run(
            [
                "/usr/bin/ditto",
                work / "local-engine",
                app / "Contents/Resources/local-engine",
            ]
        )
        install_cli(app / "Contents/Resources", expected_host)
        if identity:
            desktop_updates.configure(app, kit, run)
            sign_desktop.sign_app(app, identity, stage, run)
            from evoninfer.engine import lts, maxinfer

            maxinfer.verify_executable(
                app
                / "Contents/Resources/local-engine/libexec/evonmaxinfer"
                / lts.BINARY
            )
        else:
            run(
                [
                    "/usr/bin/codesign",
                    "--force",
                    "--sign",
                    "-",
                    "--timestamp=none",
                    app,
                ]
            )
            run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app])
        run(
            [
                sys.executable,
                ROOT / "scripts/check_desktop_runtime.py",
                app / "Contents/Resources",
            ]
        )
        bundle_office.verify_office(
            app / "Contents/Resources/local-engine/python"
        )
        (volume / "Applications").symlink_to(
            "/Applications", target_is_directory=True
        )
        image = (
            stage
            / f"{NAME}-{desktop_updates.RELEASE if identity else VERSION}-arm64.dmg"
        )
        run(
            [
                "/usr/bin/hdiutil",
                "create",
                "-format",
                "UDZO",
                "-fs",
                "HFS+",
                "-volname",
                NAME,
                "-srcfolder",
                volume,
                image,
            ]
        )
        run(["/usr/bin/hdiutil", "verify", image])
        if identity:
            submission = sign_desktop.notarize(
                image, identity, args.notary_profile, run, args.notary_keychain
            )
            print(f"Apple accepted submission {submission}")
        with image.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        checksum = image.with_suffix(".dmg.sha256")
        checksum.write_text(f"{digest}  {image.name}\n")
        destination = dist / app.name
        backup = stage / "previous.app"
        if destination.exists():
            destination.rename(backup)
        try:
            app.rename(destination)
        except OSError:
            if backup.exists():
                backup.rename(destination)
            raise
        image.replace(dist / image.name)
        checksum.replace(dist / checksum.name)
        print(f"Built {destination} and {dist / image.name}")


if __name__ == "__main__":
    main()
