"""Exercise release identity, fail-closed updates and local recovery."""

import hashlib
import io
import json
from email.message import Message

import pytest

from evoninfer import (
    config,
    frozen_pack,
    model_files,
    model_transfer,
    paged_model,
    setup_plan,
)
from evoninfer import weight_channels as channels
from evoninfer import weight_install as install
from evoninfer.connection import Connection
from evoninfer.store import Store


@pytest.fixture
def local(monkeypatch, tmp_path):
    monkeypatch.setenv("EVONINFER_HOME", str(tmp_path / "state"))
    return Store()


def test_model_index_is_pinned_and_rejects_changes(local):
    raw = (config.DATA / "weights-catalog.json").read_bytes()
    assert (
        channels.overview(local)["weights"][0]["name"] == "MemoryLake-Agent-IQ1"
    )
    assert channels.display_name("iq1-research-v2") == "iq1-research-v2"
    assert channels.contract(channels.entry("iq1-research-v1")) == (
        frozen_pack.EXPERT,
        frozen_pack.NGRAM,
    )
    data = json.loads(raw)
    data["catalog"]["weights"][0]["revision"] = "0" * 40
    with pytest.raises(ValueError, match="signed"):
        channels.verified(channels.canonical(data))
    for invalid in (b"x" * (channels.LIMIT + 1), b"{}", b"[]", b"garbage"):
        with pytest.raises(ValueError):
            channels.verified(invalid)
    with pytest.raises(ValueError):
        channels.entry("../../untrusted")


def test_weights_follow_engine_even_if_old_online_checks_were_enabled(
    local, monkeypatch
):
    from evoninfer.engine import lts

    monkeypatch.setattr(
        "urllib.request.urlopen",
        lambda *a, **k: pytest.fail("unexpected network"),
    )
    local.set("weight_auto", True)
    catalog = channels.overview(local)
    assert catalog["engine_tag"] == lts.TAG
    (item,) = catalog["weights"]
    assert item["id"] == lts.WEIGHTS
    assert (
        catalog["hub"] == channels.REPO and catalog["mirror"] == channels.MIRROR
    )
    # A mutated display record cannot redirect a subsequent installation.
    original = item["files"][0]["sha256"]
    item["files"][0]["sha256"] = "0" * 64
    assert channels.entry(lts.WEIGHTS)["files"][0]["sha256"] == original
    item["files"][0]["sha256"] = original
    assert not channels.compatible(dict(item, id="iq1-research-v2"))
    assert not channels.compatible(dict(item, minimum_build=channels.BUILD + 1))
    assert not channels.compatible(dict(item, reader="future"))
    assert not channels.compatible(
        dict(item, files=list(reversed(item["files"])))
    )
    monkeypatch.setattr(lts, "CATALOG_SHA", "0" * 64)
    with pytest.raises(ValueError, match="does not match"):
        channels.entry(lts.WEIGHTS)
    assert not channels.overview(local)["weights"]


def test_split_mirror_resumes_at_the_correct_part(local, monkeypatch):
    urls = []

    class Response(io.BytesIO):
        status = 206

    def fetch(request, timeout):
        urls.append(request.full_url)
        if len(urls) == 1:
            raise OSError("Hub unavailable")
        response = Response(b"ok")
        response.headers = Message()
        response.headers["Content-Range"] = "bytes 1-2/3"
        response.headers["Content-Length"] = "2"
        assert request.get_header("Range") == "bytes=1-2"
        assert request.get_header("Authorization") is None
        return response

    monkeypatch.setattr("urllib.request.urlopen", fetch)
    part = install.PART
    item = channels.entry("iq1-research-v1")
    src = install.Sources(item, dict(path=frozen_pack.FIRST, size=part + 3))
    with model_transfer._open(src, part + 1, part + 2) as response:
        assert (
            model_transfer._end(response, part + 1, part + 3, part + 3)
            == part + 3
        )
        assert response.read() == b"ok"
    assert item["revision"] in urls[0]
    assert urls[1].endswith(".part002")


def test_publish_and_reopen_private_full_pair(local, tmp_path, monkeypatch):
    entry = dict(channels.entry("iq1-research-v1"), files=[], delta=None)
    for name in (frozen_pack.FIRST, frozen_pack.SECOND):
        data = name.encode()
        (tmp_path / name).write_bytes(data)
        entry["files"].append(
            dict(
                file=name,
                bytes=len(data),
                sha256=hashlib.sha256(data).hexdigest(),
            )
        )
    monkeypatch.setattr(channels, "entry", lambda name: entry)

    def plan():
        return install.inventory(entry["id"], {"files": []}, {}, None, tmp_path)

    def prepare(plan):
        return install.prepare(
            plan, {}, lambda *a: None, lambda: None, lambda *a: None, workers=2
        )

    p = plan()
    assert p["mode"] == "full" and p["remaining"] == 0
    dest = prepare(p)
    assert dest == prepare(plan())
    for name in (frozen_pack.FIRST, frozen_pack.SECOND):
        assert not (dest / name).samefile(tmp_path / name)
    (dest / frozen_pack.FIRST).write_bytes(b"corrupted")
    with pytest.raises(ValueError, match="damaged"):
        plan()


def test_16gb_plan_and_last_good_choice(local, monkeypatch, tmp_path):
    monkeypatch.setattr(
        setup_plan.hardware,
        "identity",
        lambda: dict(
            chip="Apple M2 Max",
            ram_bytes=16 << 30,
            arch="arm64",
            gpu_cores=38,
            os="macOS 26.6.2",
        ),
    )
    monkeypatch.setattr(
        setup_plan.runtime,
        "installation",
        lambda: dict(
            available=False,
            gguf_available=True,
            sparse_rows=True,
            minimum="15.0",
            dependencies=False,
        ),
    )
    monkeypatch.setattr(setup_plan.runtime, "occupied", lambda port: False)
    facts = setup_plan.overview(local)
    assert facts["recommended"] == paged_model.VARIANT
    conn = Connection("http://127.0.0.1:19768/v1", "a1b2c3d4" * 6)
    c = dict(
        intent="serve",
        variant=paged_model.VARIANT,
        slots=1,
        context=16384,
        total_mib=12288,
        draft=False,
    )
    stock = setup_plan.review(local, conn, c, facts)
    assert "weight_release" not in stock["choice"]
    local.set("setup_last_ready", {"choice": stock["choice"]})
    c["weight_release"] = "iq1-research-v1"
    full = setup_plan.review(local, conn, c, facts)
    assert full["download"] == frozen_pack.EXPERT[0] + frozen_pack.NGRAM[0]
    assert (
        not full["blocks"]
        and full["experimental"]
        and not full["tool_reference"]
    )
    folder, _ = model_files.locations(c["variant"])
    for f in model_files.catalog()[c["variant"]]["files"]:
        path = folder / f["path"]
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("wb") as stream:
            stream.truncate(f["size"])
    delta = setup_plan.review(local, conn, c, facts)
    assert delta["download"] == frozen_pack.DELTA[0]
    assert full["token"] != delta["token"]
    assert (
        delta["launch_fingerprint"]
        == full["launch_fingerprint"]
        != stock["launch_fingerprint"]
    )
    assert local.setting("setup_last_ready")["choice"] == stock["choice"]
    for change in (
        dict(variant="MLX Q4"),
        dict(intent="verify"),
        dict(kernel="cpu"),
        dict(weight_release="../bad"),
    ):
        with pytest.raises(ValueError):
            setup_plan.review(local, conn, c | change, facts)


def test_offline_lts_manifest_review(tmp_path, monkeypatch):
    import tarfile
    from pathlib import Path

    from evoninfer.engine import lts

    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    from engine_lts import review_manifest

    def shard(file, bytes, sha256):
        return dict(filename=file, bytes=bytes, sha256=sha256)

    item = channels.entry(lts.WEIGHTS)
    data = dict(
        schema_version=1,
        package_id=lts.WEIGHTS,
        display_name="MemoryLake-Agent-IQ1",
        reader="iq1-ple-v1",
        license="Apache-2.0",
        repository=channels.REPO,
        mirror_repository=channels.MIRROR,
        revision=item["revision"],
        total_shard_bytes=21651525920,
        shards=[shard(**record) for record in item["files"]],
        optional_deltas=[shard(**item["delta"])],
    )
    for override in (
        dict(schema_version=True),
        dict(repository="another/source"),
        dict(shards=list(reversed(data["shards"]))),
        dict(optional_deltas=[]),
        dict(revision="0" * 40),
        dict(total_shard_bytes=0),
    ):
        with pytest.raises(ValueError, match="signed download catalog"):
            channels.check_engine_manifest(data | override)
    path = tmp_path / "weights-manifest.json"
    path.write_bytes(json.dumps(data).encode())
    tag = "v0.1.25-lts"
    archive = tmp_path / lts.archive_name(tag)
    binary = b"inert fixture"

    def stage(copies=1):
        with tarfile.open(archive, "w:gz") as package:
            prefix = archive.name.removesuffix(".tar.gz") + "/"
            for _ in range(copies):
                package.add(path, arcname=prefix + path.name)
            info = tarfile.TarInfo(prefix + lts.BINARY)
            info.size = len(binary)
            package.addfile(info, io.BytesIO(binary))
        return lts.sha(archive)

    digest = stage()
    assert (
        review_manifest(path, lts.sha(path), tag, digest)
        == hashlib.sha256(binary).hexdigest()
    )
    for manifest_sha, archive_sha in [
        (lts.sha(path), "0" * 64),
        ("0" * 64, digest),
    ]:
        with pytest.raises(ValueError, match="digest"):
            review_manifest(path, manifest_sha, tag, archive_sha)
    path.write_bytes(path.read_bytes() + b"\n")
    with pytest.raises(ValueError, match="manifests differ"):
        review_manifest(path, lts.sha(path), tag, digest)
    with pytest.raises(ValueError, match="ambiguous"):
        review_manifest(path, lts.sha(path), tag, stage(2))
    assert not (tmp_path / lts.BINARY).exists()
