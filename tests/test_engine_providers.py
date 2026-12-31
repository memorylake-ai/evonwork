"""Keep automatic routes and startup bound to the same reviewed reader."""

from types import SimpleNamespace

import pytest

from evoninfer import frozen_pack, hardware, mac_profiles, paged_model
from evoninfer.engine import lts, providers

GIB = 1 << 30


def host(size):
    return dict(
        chip="Apple M4",
        os="macOS 26.6",
        arch="arm64",
        ram_bytes=size * GIB,
        gpu_cores=10,
    )


def recommend(size):
    return mac_profiles.recommend(
        host(size), size * GIB * 3 // 4, native=True, paged=True, sparse=True
    )


@pytest.mark.parametrize("size", [16, 32, 48, 64, 96])
def test_default_provider(size):
    plan = recommend(size)
    assert plan["engine_provider"] == "evonmaxinfer"
    assert plan["variant"] == paged_model.VARIANT and not plan["draft"]
    assert set(providers.REGISTRY) == {"evonmaxinfer"}
    assert plan["context"] == 32768


@pytest.fixture
def launch(tmp_path, monkeypatch):
    monkeypatch.setattr(hardware, "identity", lambda: host(16))
    directory = tmp_path / "iq1-research-v1"
    directory.mkdir()
    (directory / frozen_pack.FIRST).write_bytes(b"placeholder")
    return SimpleNamespace(
        gguf=str(directory),
        gguf_variant=paged_model.VARIANT,
        engine_provider=recommend(16)["engine_provider"],
        gguf_release=directory.name,
    ), dict(
        total_mib=12288,
        disk_mib=12288,
        metal_limit_mib=0,
        context=32768,
        max_tokens=4096,
        idle_seconds=60,
        effort="low",
        slots=1,
    )


def test_provider_rechecks_hardware_and_budget_before_start(
    launch, monkeypatch
):
    args, profile = launch
    backend = providers.build(args, profile)
    assert backend.profile["engine_provider"] == args.engine_provider
    assert backend.profile["engine_version"] == lts.TAG
    assert backend.native is None
    with pytest.raises(ValueError, match="disk prefix cache"):
        providers.build(args, profile | dict(disk_mib=0))
    for option in ("metal_limit_mib", "total_mib"):
        with pytest.raises(ValueError, match="12 GiB"):
            providers.build(args, profile | {option: 12287})
    with pytest.raises(ValueError, match="one conversation"):
        providers.build(args, profile | dict(slots=2))
    monkeypatch.setattr(hardware, "identity", lambda: host(8))
    with pytest.raises(ValueError, match="16 GiB"):
        providers.build(args, profile)


@pytest.mark.parametrize(
    "override",
    [
        {"engine_provider": name}
        for name in ("unknown", "nanoattention-metal", "llama-cpp")
    ]
    + [
        {"gguf_variant": paged_model.BALANCED},
        {"gguf_release": "unverified"},
        {"gguf": "/wrong/package"},
        {"gguf_cpu": True},
        {"gguf_draft": True},
    ],
)
def test_reject_unknown_provider_or_wrong_weight_format(launch, override):
    args, profile = launch
    with pytest.raises(ValueError, match="MemoryLake-Agent-IQ1"):
        providers.build(SimpleNamespace(**(vars(args) | override)), profile)


def test_vanished_reader_blocks_startup(tmp_path, monkeypatch):
    from evoninfer.engine import maxinfer

    monkeypatch.setattr(maxinfer.config, "build_dir", lambda: tmp_path)
    with pytest.raises(ValueError, match="Missing EvonWork LTS"):
        maxinfer.executable()


@pytest.mark.parametrize("cores", [14, 38])
def test_mac_gpu_detection_without_display_server(monkeypatch, cores):
    import plistlib

    def read(command):
        assert command == [
            "/usr/sbin/ioreg",
            "-r",
            "-c",
            "AGXAccelerator",
            "-a",
        ]
        return plistlib.dumps([{}, {"gpu-core-count": cores}]).decode()

    monkeypatch.setattr(hardware, "_read", read)
    assert hardware._gpu_cores() == cores


@pytest.mark.parametrize("reading", [None, 0, True, -1, "14"])
def test_mac_gpu_unknown_requires_valid_second_probe(monkeypatch, reading):
    import plistlib

    data = (
        plistlib.dumps([{"gpu-core-count": reading}]).decode()
        if reading is not None
        else ""
    )
    monkeypatch.setattr(
        hardware,
        "_read",
        lambda args: data if args[0].endswith("ioreg") else "",
    )
    assert hardware._gpu_cores() is None
    monkeypatch.setattr(
        hardware,
        "_read",
        lambda args: (
            data
            if args[0].endswith("ioreg")
            else '{"SPDisplaysDataType":[{"sppci_cores":"14"}]}'
        ),
    )
    assert hardware._gpu_cores() == 14
