"""EvonWork's approved external engine and discovery of newer stable LTS assets."""

import hashlib
import json
import re
import tarfile
import tempfile
import urllib.request
from pathlib import Path

REPO = "flyinweb/evonmaxinfer"
TAG = "v0.1.41-lts"
REVISION = "328ec43d9cf203f2267991e26af2ca8199dbae7e"
CONTRACT = "evonwork-v1"
MANIFEST = "weights-manifest.json"
MANIFEST_SHA = (
    "f899560613cf61896800b42167a3e7a4b43e440f25ca86db48ad635e1f74ef1d"
)
WEIGHTS = "iq1-research-v1"
CATALOG_SHA = "81241a8071f40264628d333f9688b225d8a9c74be278e615345b206f792201ee"
BINARY = "evonmaxinfer-server"
ARCHIVE_SHA = "09f8a9509e6e0c09b88c3f4daafd08d31cf8a7059824584d958578d5e9f6af50"
BINARY_SHA = "cafc7708305e97d721abafa221a8fad18c31f80db0cb3d64b12cb01de420dc75"
LIMIT = 128 << 20


def version(tag):
    """Return numeric release components only for exact stable LTS tags."""
    match = re.fullmatch(r"v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)-lts", tag)
    return tuple(map(int, match.groups())) if match else ()


def archive_name(tag):
    """Select the official Apple silicon distribution."""
    if not version(tag):
        raise ValueError("Expected a stable LTS release tag.")
    return f"evonmaxinfer-{tag}-aarch64-apple-darwin.tar.gz"


def newest(releases):
    """Never downgrade or silently fall back if the latest LTS lacks an asset."""
    candidates = {
        r["tag_name"]: r
        for r in releases
        if r.get("draft") is False
        and r.get("prerelease") is False
        and version(r.get("tag_name", "")) > version(TAG)
    }
    if not candidates:
        return None
    tag = max(candidates, key=version)
    name = archive_name(tag)
    assets = [x for x in candidates[tag]["assets"] if x["name"] == name]
    if len(assets) != 1 or not re.fullmatch(
        r"sha256:[a-f0-9]{64}", assets[0].get("digest") or ""
    ):
        raise ValueError(f"Missing verified Apple silicon asset for {tag}.")
    return tag, assets[0]["digest"][7:]


def discover():
    """Inspect published releases independently of GitHub latest ordering."""
    releases = []
    for page in range(1, 101):
        url = f"https://api.github.com/repos/{REPO}/releases?per_page=100&page={page}"
        with urllib.request.urlopen(url, timeout=15) as response:
            batch = json.load(response)
        releases.extend(batch)
        if len(batch) < 100:
            return newest(releases)
    raise ValueError("Incomplete LTS release listing.")


def sha(path):
    """Return the file digest without buffering the entire file."""
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def download(folder, tag=TAG, checksum=ARCHIVE_SHA):
    """Stage a data archive only. Remote discovery never grants execution trust."""
    folder = Path(folder)
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    name = archive_name(tag)
    target = folder / name
    if target.is_file() and not target.is_symlink() and sha(target) == checksum:
        return target
    url = f"https://github.com/{REPO}/releases/download/{tag}/{name}"
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        path = Path(tmp) / name
        with (
            urllib.request.urlopen(url, timeout=60) as response,
            path.open("xb") as output,
        ):
            while data := response.read(1 << 20):
                if output.tell() + len(data) > LIMIT:
                    raise ValueError("Engine archive exceeds size limit.")
                output.write(data)
        if sha(path) != checksum:
            raise ValueError("Engine archive digest mismatch.")
        path.chmod(0o600)
        path.replace(target)
    return target


def approved_files(folder):
    """Only the audited archive can enter a build. Never extract arbitrary paths."""
    path = download(folder)
    with path.open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest() != ARCHIVE_SHA:
            raise ValueError("Unapproved engine archive.")
        file.seek(0)
        with tarfile.open(fileobj=file, mode="r:gz") as archive:
            files = {}
            from evoninfer import weight_channels

            prefix = archive_name(TAG).removesuffix(".tar.gz") + "/"
            for name in (BINARY, "LICENSE", "README.md", MANIFEST):
                matches = [m for m in archive if m.name == prefix + name]
                limit = weight_channels.LIMIT if name == MANIFEST else LIMIT
                if (
                    len(matches) != 1
                    or not matches[0].isfile()
                    or not 0 < matches[0].size <= limit
                ):
                    raise ValueError("Invalid engine release member.")
                files[name] = archive.extractfile(matches[0]).read()
    if hashlib.sha256(files[MANIFEST]).hexdigest() != MANIFEST_SHA:
        raise ValueError("Unapproved engine weight manifest.")
    weight_channels.check_engine_manifest(json.loads(files[MANIFEST]))
    if hashlib.sha256(files[BINARY]).hexdigest() != BINARY_SHA:
        raise ValueError("Engine executable digest mismatch.")
    return files


def update_status(store):
    """Report the pinned version separately from an inert downloaded archive."""
    return dict(
        tag=TAG,
        enabled=store.setting("engine_lts_auto", True),
        candidate=store.setting("engine_lts_staged", None),
        state=store.setting("engine_lts_check", "pending"),
    )


def stage_latest(store, directory):
    """Check once per day, without exposing any client or model information."""
    import time

    if not store.setting("engine_lts_auto", True):
        return
    now = int(time.time())
    if 0 <= now - store.setting("engine_lts_checked_at", 0) < 86400:
        return
    try:
        candidate = discover()
        if not store.setting("engine_lts_auto", True):
            return
        if candidate:
            download(directory, *candidate)
        store.set("engine_lts_staged", candidate[0] if candidate else None)
        store.set("engine_lts_check", "ready" if candidate else "current")
        store.set("engine_lts_checked_at", now)
    except (ValueError, OSError, KeyError, TypeError):
        store.set("engine_lts_check", "unavailable")
