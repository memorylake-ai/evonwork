"""Guard the upstream release boundary and Work's session prefix contract."""

import hashlib
import io
import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from evoninfer import config
from evoninfer.engine import lts, maxinfer, providers
from evoninfer.engine.completions import collect
from evoninfer.http import RequestError


def release(tag, **flags):
    return dict(
        tag_name=tag,
        draft=flags.get("draft", False),
        prerelease=flags.get("prerelease", False),
        assets=[
            dict(
                name=f"evonmaxinfer-{tag}-aarch64-apple-darwin.tar.gz",
                digest="sha256:" + "a" * 64,
            )
        ],
    )


def test_only_newest_stable_lts():
    skip = [
        release("v10.0.0"),
        release("v11.2.0-lts", draft=True),
        release("v12.0.0-lts", prerelease=True),
        release("main"),
        release("lts/v0.3.9"),
        release("v9.4.5-lts-rc1"),
        release(lts.TAG),
        release("v0.1.23-lts"),
    ]
    assert lts.newest(skip) is None
    assert lts.newest(
        skip + [release("v0.10.0-lts"), release("v0.9.9-lts")]
    ) == ("v0.10.0-lts", "a" * 64)
    with pytest.raises(ValueError):
        lts.newest(
            [release("v0.10.0-lts") | dict(assets=[]), release("v0.9.9-lts")]
        )


def test_traverse_pages(monkeypatch):
    pages = [[release("v2.0.0")] * 100, [release("v0.2.0-lts")]]

    def get(url, timeout):
        assert url.startswith(
            "https://api.github.com/repos/flyinweb/evonmaxinfer/releases?"
        )
        return io.BytesIO(json.dumps(pages.pop(0)).encode())

    monkeypatch.setattr(lts.urllib.request, "urlopen", get)
    assert lts.discover()[0] == "v0.2.0-lts"


def test_stage_is_data_never_execution(tmp_path, monkeypatch):
    data = b"test archive"
    monkeypatch.setattr(
        lts.urllib.request, "urlopen", lambda *a, **k: io.BytesIO(data)
    )
    tag = "v0.10.0-lts"
    with pytest.raises(ValueError, match="digest"):
        lts.download(tmp_path, tag, "0" * 64)
    assert not list(tmp_path.iterdir())
    target = lts.download(tmp_path, tag, hashlib.sha256(data).hexdigest())
    assert (
        target.stat().st_mode & 0o777 == 0o600 and target.read_bytes() == data
    )
    with pytest.raises(ValueError):
        lts.approved_files(tmp_path)


def test_private_launch(tmp_path):
    args = maxinfer.arguments(
        Path("/runtime"), tmp_path / "file", 32768, 23999, tmp_path, 12544
    )
    for key, value in {
        "--host": "127.0.0.1",
        "--max-concurrent": "1",
        "--ttft-presets": "evonwork",
        "--ttft-cache-dir": tmp_path,
        "--ttft-ssd-gb": "12.25",
    }.items():
        assert args[args.index(key) + 1] == value
    assert "--ttft-config" not in args
    assert "--no-ttft-warmup" not in args and "--admin-key" not in args


def test_contract():
    health = dict(
        model=config.MODEL,
        version=lts.TAG[1:-4],
        backend="native-metal",
        active_core_limit_gib=12,
        auth_enabled=True,
        contract_version="evonwork-v1",
        release_channel="lts",
        lts=True,
        status="ok",
        concurrency={"max_concurrent": 1},
        native_tool_calling=True,
        weights_manifest=dict(
            manifest_sha256=lts.MANIFEST_SHA, package_id=lts.WEIGHTS
        ),
        structured_output=dict(
            enabled=True,
            json_object=True,
            json_schema=True,
            constrained_decoding=True,
            independent_verifier=True,
        ),
        request_provenance=dict(enabled=True),
    )
    base = "evonwork-desktop-standard-40-low"
    session = "evonwork-desktop-standard-40-session-low"
    others = [f"preset-{i}" for i in range(9)]
    digest = "c2b1c03154275d67803be56839ceef7c66c7bea05b25fe9cf30d8065e1111315"
    status = dict(
        warmup_ready=True,
        effective_slots=1,
        cartridge_ids=[*others, base, session],
        cartridge_fixture_sha256={base: digest},
        registered_adapters=["evonwork"],
        enabled=True,
        configured_cartridges=11,
        pinned_cartridges=12,
        nvme_entries=12,
        max_ssd_bytes=12 << 30,
    )
    maxinfer.check_contract(health, status, 12288)
    for key in health:
        with pytest.raises(ValueError):
            maxinfer.check_contract(
                {k: v for k, v in health.items() if k != key}, status, 12288
            )
    for bad in (
        dict(registered_adapters=["pi-agent"]),
        dict(enabled=False),
        dict(configured_cartridges=0),
        dict(configured_cartridges=9),
        dict(warmup_ready=False),
        dict(effective_slots=2),
        dict(cartridge_ids=[*others, base, "other"]),
        dict(cartridge_ids=[*others, session, "other"]),
        dict(cartridge_ids=[*others, base, base]),
        dict(cartridge_ids=[*others, base, session, session]),
        dict(cartridge_ids=[*others, base, {}]),
        dict(cartridge_fixture_sha256=None),
        dict(cartridge_fixture_sha256={base: "0" * 64}),
        dict(cartridge_fixture_sha256={session: digest}),
        dict(pinned_cartridges=9),
        dict(nvme_entries=9),
        dict(nvme_entries="12"),
        dict(max_ssd_bytes=20 << 30),
    ):
        with pytest.raises(ValueError):
            maxinfer.check_contract(health, status | bad, 12288)


def test_scope_and_forwarding():
    payload = dict(
        model=config.MODEL,
        messages=[dict(role="user", content="Hello")],
        nanoattention_options=dict(fit_output_to_context=True),
        prompt_cache_key="work",
    )

    def prepare(app, user):
        return maxinfer.Backend.prepare_scoped(
            SimpleNamespace(maximum=4096, effort="low"),
            payload | dict(user=user),
            app,
        )

    request, emit, fit = prepare("a", "x")
    assert (
        emit is None
        and fit
        and request["stream_options"] == {"include_usage": True}
    )
    assert request["messages"] == payload["messages"]
    assert (
        len(
            {
                prepare(a, u)[0]["prompt_cache_key"]
                for a, u in [("a", "x"), ("a", "y"), ("b", "x")]
            }
        )
        == 3
    )
    assert prepare("a", "x")[0] == request


def test_stream_without_created_and_partial_failure():
    chunks = [
        dict(
            id="x",
            choices=[dict(delta=dict(content="42"), finish_reason="stop")],
        ),
        dict(
            id="x",
            choices=[],
            usage=dict(
                prompt_tokens=70,
                completion_tokens=2,
                prompt_tokens_details=dict(cached_tokens=64),
            ),
        ),
    ]
    stream = [b"data: " + json.dumps(c).encode() for c in chunks]
    for bad in (stream, stream[:1] + [b"data: [DONE]"]):
        with pytest.raises(RequestError):
            collect(bad, None)
    answer = collect(stream + [b"data: [DONE]"], None)
    assert answer["choices"][0]["message"]["content"] == "42"
    assert answer["nanoattention"]["reused_prefix_tokens"] == 64


@pytest.mark.parametrize(
    "chip,cores,gib", [("Apple M1 Pro", 14, 16), ("Apple M2 Max", 38, 96)]
)
def test_device_profile(chip, cores, gib):
    from evoninfer import mac_profiles

    host = dict(
        os="macOS 26.6",
        arch="arm64",
        chip=chip,
        gpu_cores=cores,
        ram_bytes=gib << 30,
    )
    plan = mac_profiles.recommend(
        host, 12 << 30, native=False, paged=True, sparse=True
    )
    assert plan["engine_provider"] == "evonmaxinfer" and plan["id"] == "iq1"
    assert providers.restart_limits(plan)["slots"] == 1


def test_background_check_is_optional_throttled_and_never_activates(
    tmp_path, monkeypatch
):
    from evoninfer.store import Store

    store = Store(tmp_path / "db")
    checks = []
    staged = []
    tag = "v0.15.0-lts"

    def discover():
        checks.append(1)
        return tag, "f" * 64

    monkeypatch.setattr(lts, "discover", discover)
    monkeypatch.setattr(lts, "download", lambda *args: staged.append(args))
    store.set("engine_lts_auto", False)
    lts.stage_latest(store, tmp_path)
    assert not checks
    store.set("engine_lts_auto", True)
    lts.stage_latest(store, tmp_path)
    lts.stage_latest(store, tmp_path)
    assert len(checks) == 1 and staged == [(tmp_path, tag, "f" * 64)]
    info = lts.update_status(store)
    assert info["candidate"] == tag and info["tag"] == "v0.1.41-lts"


@pytest.mark.parametrize(
    "path",
    [
        "desktop/work-browser/index.js",
        "desktop/core/src/work-profile.json",
        "desktop/core/src/work.rs",
        "desktop/core/src/turn.rs",
        "desktop/core/src/upstream.rs",
        "desktop/core/src/memory/mod.rs",
        "desktop/core/src/memory/projection.rs",
    ],
)
def test_work_ttft_change_requires_fresh_issue(tmp_path, monkeypatch, path):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    import check_work_ttft as check

    monkeypatch.setattr(check, "ROOT", tmp_path)
    plugin = tmp_path / path
    plugin.parent.mkdir(parents=True)
    plugin.write_text("v1")
    record = dict(issue=check.PREFIX + "30", sha256=check.fingerprint(tmp_path))
    check.validate(record)
    plugin.write_text("v2")
    with pytest.raises(ValueError):
        check.validate(record)
    change = dict(record, sha256=check.fingerprint(tmp_path))
    with pytest.raises(ValueError):
        check.validate(change, record)
    check.validate(dict(change, issue=check.PREFIX + "32"), record)


def test_lts_resident_and_mapped_charges_are_distinct(monkeypatch, tmp_path):
    import os

    from evoninfer import memory

    model = tmp_path / "experts"
    model.write_bytes(b"0" * 100)
    backend = maxinfer.Backend(
        model,
        dict(
            context=32768,
            max_tokens=4096,
            effort="low",
            engine_limit_bytes=140,
            idle_seconds=0,
        ),
    )
    guard = backend.guard
    guard.close()
    monkeypatch.setattr(memory, "pressure", lambda: 1)
    rss = 70
    monkeypatch.setattr(
        memory,
        "usage_bytes",
        lambda pid: (10, 20) if pid == os.getpid() else (15, rss),
    )
    guard.check()
    assert guard.last_budget_check["startup_bytes"] == 100
    backend.native = SimpleNamespace(
        process=SimpleNamespace(pid=123456789, poll=lambda: None)
    )
    guard.check()
    first = guard.snapshot()
    assert first["peak_footprint_bytes"] == 25
    assert first["peak_resident_bytes"] == 90
    assert first["peak_bytes"] == 125
    assert guard.last_budget_check["startup_bytes"] == 0
    rss = 125
    with pytest.raises(RequestError, match="requires at least"):
        guard.check()
    assert (
        guard.snapshot()["peak_resident_bytes"]
        == guard.snapshot()["peak_bytes"]
        == 145
    )


def test_lts_verified_sources_separate_eos_and_reject_inconsistent_counts():
    from evoninfer.telemetry import Measurement

    base = dict(
        request_id="evon-2",
        decode_mode="target_plus_mtp",
        completion_tokens=3,
        sources_total=3,
        speculative_accepted=2,
        speculative_proposed=2,
        token_path="TDT",
        ordered_sources=["target", "draft", "target"],
        lookup_status="unsupported",
        lookup_accepted=None,
        expert_routing_status="unavailable_gpu_resident",
        expert_path=None,
        sources_truncated=False,
        finish_reason="stop",
    )

    def grade(**values):
        worker = SimpleNamespace(read=lambda route: base | values)
        m = Measurement("/v1/chat/completions")
        m.engine_provenance(
            worker,
            "evon-2",
            dict(
                usage={"completion_tokens": 3},
                nanoattention={},
                choices=[{"finish_reason": "stop"}],
            ),
        )
        return m.data

    assert grade()["engine_sources"] == "TDT"
    assert grade(speculative_accepted=1)["provenance_status"] == "verified"
    for change in (
        dict(request_id="evon-3"),
        dict(finish_reason="length"),
        dict(speculative_accepted=3, speculative_proposed=3),
        dict(token_path="TTD"),
        dict(lookup_accepted=0),
        dict(decode_mode="target_only"),
        dict(expert_path=[]),
    ):
        assert grade(**change)["provenance_status"] == "unavailable"


def test_signed_lts_checks_inline_requirement_and_fails_closed(
    tmp_path, monkeypatch
):
    app = tmp_path / "EvonWork.app"
    folder = app / "Contents/Resources/local-engine/libexec"
    binary = folder / "evonmaxinfer" / lts.BINARY
    binary.parent.mkdir(parents=True)
    binary.write_bytes(b"Developer ID changes the digest")
    binary.chmod(0o755)
    monkeypatch.setattr(config, "build_dir", lambda: folder)
    checks = []

    def verify(command, *, check, timeout):
        assert check and timeout > 0
        assert command == [
            "/usr/bin/codesign",
            "--verify",
            "--strict",
            "--deep",
            "-R",
            '=anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio"',
            app,
        ]
        checks.append(command)
        if len(checks) > 1:
            raise maxinfer.subprocess.CalledProcessError(1, command)

    monkeypatch.setattr(maxinfer.subprocess, "run", verify)
    assert maxinfer.executable() == binary
    with pytest.raises(maxinfer.subprocess.CalledProcessError):
        maxinfer.executable()
    assert len(checks) == 2


def test_lts_cache_diagnostics_refresh_and_unload(monkeypatch):
    import threading
    from contextlib import nullcontext

    from evoninfer import connection

    monkeypatch.setattr("evoninfer.hardware.sample", lambda: {})
    worker = object.__new__(maxinfer.Worker)
    worker.disk_mib = 12288
    worker.sample_time = 0
    worker.sample_lock = threading.Lock()
    worker.process = SimpleNamespace(pid=42, poll=lambda: None)
    worker.ttft = maxinfer.cache_sample(dict(cache_hits_total=1))
    backend = object.__new__(maxinfer.Backend)
    backend.native = worker
    backend.profile = dict(persistent_prefix=True)
    backend.worker_starts = backend.failures = 0
    backend.gate = maxinfer.GatewayGate(1)
    backend.active = True
    backend.context = 32768
    store = SimpleNamespace(setting=lambda key, default=None: default)

    def snapshot():
        return connection.server_snapshot(store, backend)["agent_prefix"]

    assert snapshot()["cache_hits_total"] == 1
    backend.active = False

    def request(route, timeout):
        assert route == "/v1/ttft/status" and timeout < 1
        data = dict(
            max_ssd_bytes=12 << 30,
            cache_hits_total=2,
            nvme_bytes=0,
            startup_warmup_ms=327.25,
            private_path="secret",
            nvme_entries=-1,
            cached_tokens_total=True,
        )
        return nullcontext(io.BytesIO(json.dumps(data).encode()))

    worker.request = request
    sample = snapshot()
    assert sample.pop("sampled_at") > 10**12
    assert sample == dict(
        enabled=True,
        max_ssd_bytes=12 << 30,
        cache_hits_total=2,
        nvme_bytes=0,
        startup_warmup_ms=327.25,
    )

    def timeout(*args, **kwargs):
        raise TimeoutError

    worker.request = timeout
    before = snapshot()
    worker.sample_time = 0
    assert snapshot() == before
    backend.native = None
    assert snapshot() == dict(enabled=True)


def test_work_cache_scope_is_stable_and_private(tmp_path):
    from evoninfer.bot_gateway import BotGateway

    def scope(path, key="owner", endpoint="http://127.0.0.1:18767/v1"):
        gateway = BotGateway(
            SimpleNamespace(credentials=lambda: (endpoint, key)),
            config.MODEL,
            prefix_workspace=path,
        )
        try:
            return gateway.prompt_cache_key
        finally:
            gateway.loop.close()

    other = tmp_path / "other"
    other.mkdir()
    first = scope(tmp_path)
    assert first == scope(tmp_path)
    assert first != scope(other)
    assert first != scope(tmp_path, "another-key")
    remote = "https://example.com/v1"
    assert scope(tmp_path, endpoint=remote) != scope(tmp_path, endpoint=remote)
