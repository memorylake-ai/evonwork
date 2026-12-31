"""Signed weight metadata bound to the approved engine LTS."""

import base64
import functools
import hashlib
import json
import re
import subprocess
import tempfile
from pathlib import Path

from evoninfer import config
from evoninfer import frozen_pack as pack
from evoninfer.engine import lts

BUILD = 21
READER = "iq1-ple-v1"
REPO = "flyinweb/evoninfer-weights"
MIRROR = "memorylake-ai/evoninfer-weights"
LIMIT = 65536


def canonical(data):
    """Encode catalog fields deterministically for detached signatures."""
    return json.dumps(data, sort_keys=True, separators=(",", ":")).encode()


def contract(item):
    """Return only the reviewed two-shard layout."""
    return tuple((f["bytes"], f["sha256"]) for f in item["files"])


def _validate(item):
    if set(item) != {
        "id",
        "revision",
        "reader",
        "minimum_build",
        "files",
        "delta",
    } or not (
        re.fullmatch(r"iq1-research-v[1-9][0-9]{0,5}", item["id"])
        and re.fullmatch("[a-f0-9]{40}", item["revision"])
        and re.fullmatch("[a-z0-9-]{1,40}", item["reader"])
        and type(item["minimum_build"]) is int
        and item["minimum_build"] > 0
        and [f["file"] for f in item["files"]] == [pack.FIRST, pack.SECOND]
        and all(
            set(f) == {"file", "bytes", "sha256"}
            and type(f["bytes"]) is int
            and 0 < f["bytes"] <= 32 << 30
            and re.fullmatch("[a-f0-9]{64}", f["sha256"])
            for f in item["files"]
        )
    ):
        raise ValueError("Invalid IQ1 release metadata.")
    if item["delta"] is not None and (
        contract(item) != (pack.EXPERT, pack.NGRAM)
        or item["delta"]
        != dict(file="iq1.evondelta", bytes=pack.DELTA[0], sha256=pack.DELTA[1])
    ):
        raise ValueError("Unsupported reconstruction contract.")


def verified(raw):
    """Keep the cached signature result private, including nested file records."""
    return json.loads(_verified_bytes(raw))


@functools.lru_cache(maxsize=8)
def _verified_bytes(raw):
    """Use the system verifier and a public key sealed in the app."""
    if len(raw) > LIMIT:
        raise ValueError("The model index exceeds the size limit.")
    try:
        data = json.loads(raw)
        catalog = data["catalog"]
        with tempfile.TemporaryDirectory() as folder:
            sig = Path(folder) / "signature"
            sig.write_bytes(base64.b64decode(data["signature"], validate=True))
            subprocess.run(
                [
                    "/usr/bin/openssl",
                    "dgst",
                    "-sha256",
                    "-verify",
                    str(config.DATA / "weights-public.pem"),
                    "-signature",
                    str(sig),
                ],
                input=canonical(catalog),
                capture_output=True,
                check=True,
                timeout=5,
            )
        weights = catalog["weights"]
        if not (
            catalog["schema"] == 1
            and type(catalog["serial"]) is int
            and catalog["serial"] > 0
            and weights
            and len({w["id"] for w in weights}) == len(weights)
        ):
            raise ValueError
        for item in weights:
            _validate(item)
        return canonical(catalog)
    except (
        TypeError,
        KeyError,
        ValueError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        raise ValueError("Cannot verify the signed model index.") from exc


def current():
    """Use only the signed weight package bound to this reviewed engine."""
    raw = (config.DATA / "weights-catalog.json").read_bytes()
    if hashlib.sha256(raw).hexdigest() != lts.CATALOG_SHA:
        raise ValueError("The bundled model catalog does not match this LTS.")
    catalog = verified(raw)
    items = [w for w in catalog["weights"] if compatible(w)]
    if len(items) != 1:
        raise ValueError("Missing or ambiguous LTS weight package.")
    return dict(catalog, weights=items)


def compatible(item):
    """Require the exact package and both approved shard identities."""
    return (
        item["id"] == lts.WEIGHTS
        and item["reader"] == READER
        and item["minimum_build"] <= BUILD
        and contract(item) == (pack.EXPERT, pack.NGRAM)
    )


def entry(name):
    """Resolve an approved compatible release by identifier."""
    for item in current()["weights"]:
        if name == item["id"] and compatible(item):
            return item
    raise ValueError(
        "Choose an IQ1 release supported by this version of EvonWork."
    )


def release_files():
    """Ordered file identities used by the installer and the signed Mac checks."""
    return [
        dict(path=f["file"], size=f["bytes"], digest="sha256:" + f["sha256"])
        for f in entry(lts.WEIGHTS)["files"]
    ]


def display_name(release):
    """Keep presentation independent of pinned file paths and catalog IDs."""
    return "MemoryLake-Agent-IQ1" if release == lts.WEIGHTS else release


def check_engine_manifest(manifest):
    """Match the upstream manifest to the exact signed download identities."""
    item = entry(lts.WEIGHTS)

    def shard(record):
        return dict(
            filename=record["file"],
            bytes=record["bytes"],
            sha256=record["sha256"],
        )

    expected = dict(
        schema_version=1,
        package_id=item["id"],
        display_name=display_name(item["id"]),
        reader=item["reader"],
        license="Apache-2.0",
        repository=REPO,
        mirror_repository=MIRROR,
        revision=item["revision"],
        total_shard_bytes=sum(f["bytes"] for f in item["files"]),
        shards=[shard(f) for f in item["files"]],
        optional_deltas=[shard(item["delta"])] if item["delta"] else [],
    )
    if canonical(manifest) != canonical(expected):
        raise ValueError(
            "Engine weights differ from the signed download catalog."
        )


def overview(store):
    """Describe model updates without initiating network access."""
    status = dict(engine_tag=lts.TAG, reader=READER, hub=REPO, mirror=MIRROR)
    try:
        catalog = current()
        return dict(
            status,
            serial=catalog["serial"],
            weights=[
                dict(w, name=display_name(w["id"]), compatible=compatible(w))
                for w in catalog["weights"]
            ],
        )
    except (OSError, ValueError):
        return dict(
            status,
            weights=[],
            error="LTS weights could not be verified. Reinstall EvonWork.",
        )
