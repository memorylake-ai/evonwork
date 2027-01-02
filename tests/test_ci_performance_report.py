"""Offline replay and negative tests. Never start a model or contact a Mac."""

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import ci_performance_report as ci  # noqa: E402

M1 = "m1-pro-16"
M2 = "m2-max-96"
RECORD = dict(tag="v0.11.2", source="b" * 40, sha256="c" * 64)


def fixture(role):
    # Reuse the frozen stream transcript inside a synthetic identity only in tests.
    path = sorted((ci.STUDY / "attempts").glob("*/cases.json"))[role == M2]
    raw = json.loads(path.read_bytes())
    chip, ram = ci.mac_pair.HOSTS[role]
    model = "Mac14,5" if role == M2 else "MacBookPro18,3"
    host = ci.mac_pair.parse(role, [f"{chip}\t{ram}\t{model}\t26.6\t25G83"], [])
    return dict(
        **RECORD,
        schema=1,
        host=host,
        virtual_mac=False,
        profile=dict(ci.PROFILE),
        weights=dict(ci.WEIGHTS),
        runtime_id=("1" if role == M1 else "2") * 32,
        measured_at="2026-12-20T01:00:00Z",
        completed_at="2026-12-20T01:10:00Z",
        **{
            k: raw[k]
            for k in ("primer", "primer_finished", "cold", "warm", "guard")
        },
    )


def test_cold_limits_preserve_previous_installer_verdicts():
    for role, limit in ((M1, 100), (M2, 50)):
        assert ci.cold_limit_s("v0.11.1", role) == 44
        assert ci.cold_limit_s("v0.12.0", role, "a" * 64) == limit
        assert ci.cold_limit_s("v0.13.0", role) == limit
    historical = {
        digest[:8]: tuple(
            ci.cold_limit_s("v0.12.0", role, digest) for role in (M1, M2)
        )
        for digest in ci.ARCHIVED_COLD_LIMITS
    }
    assert historical == {
        "1d890d5d": (44, 44),
        "67dc2d1c": (44, 44),
        "d3aac42f": (86, 44),
    }


def test_both_macs_offline(monkeypatch, tmp_path):
    report = dict(machines={}, errors=[])
    for role in ci.mac_pair.HOSTS:
        path = tmp_path / ci.receipt_files(RECORD)[role + "_performance_sha256"]
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(fixture(role)))
    ci.collect(report, RECORD, tmp_path)
    assert not report["errors"]
    assert report["machines"][M1]["cases"]["code"]["cold_limit_s"] == 44
    assert not report["machines"][M1]["cases"]["code"]["within_target"]
    assert report["machines"][M2]["cases"]["agent"]["within_target"]
    assert (
        report["machines"][M1]["cases"]["agent"]["increment"]["new_input"]
        == 1024
    )
    assert report["historical_source"]["source_speed_pass"] is False


@pytest.mark.parametrize(
    "change",
    [
        lambda d: d.update(sha256="0" * 64),
        lambda d: d.update(source="0" * 40),
        lambda d: d.update(tag="v0.11.1"),
        lambda d: d.update(simulated_ram=16 << 30),
        lambda d: d.update(virtual_mac=True),
        lambda d: d.update(host=fixture(M2)["host"]),
        lambda d: d["weights"].clear(),
        lambda d: d["profile"].update(context=16384),
        lambda d: d["guard"].update(peak_bytes=ci.LIMIT + 1),
        lambda d: d["cold"].pop(),
        lambda d: d["cold"][0]["calls"][0].update(cached=1),
        lambda d: d["cold"][0]["calls"][2].update(answer="wrong"),
        lambda d: d["warm"][1]["calls"][2].update(done=False),
        lambda d: d["warm"][1]["calls"][2].update(cached=0),
    ],
)
def test_reject_substitution_and_bad_streams(change):
    data = fixture(M1)
    change(data)
    with pytest.raises(ValueError):
        ci.grade(RECORD, M1, data)


def test_missing_pair_emits_reports_then_fails(monkeypatch, tmp_path):
    monkeypatch.setattr(ci, "current_release", lambda: RECORD)
    monkeypatch.setenv("GITHUB_STEP_SUMMARY", str(tmp_path / "summary"))
    monkeypatch.setenv("GITHUB_RUN_ID", "123")
    monkeypatch.setenv("GITHUB_RUN_ATTEMPT", "2")
    monkeypatch.setattr(
        ci,
        "receipt_files",
        lambda r: {
            role + "_performance_sha256": str(tmp_path / role)
            for role in ci.mac_pair.HOSTS
        },
    )
    (tmp_path / M1).write_text(json.dumps(fixture(M1)))
    with pytest.raises(ValueError, match="missing or invalid"):
        ci.generate(tmp_path)
    text = (tmp_path / "performance.md").read_text()
    data = json.loads((tmp_path / "performance.json").read_text())
    assert text == (tmp_path / "summary").read_text()
    assert data["status"] == "BLOCKED" and list(data["machines"]) == [M1]
    assert M2 in text and "Run 123 · attempt 2" in text


def test_previous_installer_has_no_paired_claim(monkeypatch, tmp_path):
    monkeypatch.delenv("GITHUB_STEP_SUMMARY", raising=False)
    record = json.loads((ci.PUBLIC / "releases/v0.11.1.json").read_bytes())
    monkeypatch.setattr(ci, "current_release", lambda: record)
    ci.generate(tmp_path)
    data = json.loads((tmp_path / "performance.json").read_text())
    assert data["machines"] == {} and data["smoke"]["ttft_ms"] == 154
    assert data["status"] == "Historical evidence only"
    with pytest.raises(ValueError):
        ci.generate(tmp_path, "v0.11.2")
    assert "BLOCKED" in (tmp_path / "performance.md").read_text()


def test_all_workflows_require_report():
    folder = ci.ROOT / ".github/workflows"
    for path in folder.glob("*.yml"):
        if path.name != "report.yml":
            assert (
                "  performance-report:\n    uses: ./.github/workflows/report.yml"
                in path.read_text()
            )
    workflow = (folder / "report.yml").read_text()
    assert "if-no-files-found: error" in workflow and "if: always()" in workflow
    assert "owner-approval" in workflow and "self-hosted" not in workflow
    assert "measure_mac_performance" not in workflow


def test_collector_stops_after_runtime_change(monkeypatch):
    import measure_mac_performance as runner

    ids = iter(["a" * 32, "b" * 32])

    class FakeConnection:
        def request(self, *args, **kwargs):
            return dict(
                engine_profile=ci.PROFILE,
                runtime_id=next(ids),
                memory_guard=dict(
                    blocked=False, limit_bytes=ci.LIMIT, peak_bytes=1
                ),
            )

        def credentials(self):
            return "http://127.0.0.1:1/v1", "test"

    monkeypatch.setattr(runner, "ask", lambda *a: ("READY", []))
    monkeypatch.setattr(runner, "run_case", lambda *a: None)
    data = {"tag": "v0.12.0"}
    with pytest.raises(ValueError, match="restarted"):
        runner.measure(FakeConnection(), data, lambda: None)
    assert len(data["cold"]) == 1 and "warm" not in data


def test_lts_continuation_calibration_preserves_old_cases_and_delta():
    import mac16_delta_cases as delta
    from agent_32k_cases import fingerprint, payload

    for kind, digest in {
        "agent": "94f951139d72f8dfff282c29942498f1a081e78e882ac9d7294463f3251cbf45",
        "code": "a6b44d5645aa6bec703af70ab1e42ed139af5aefe220de8f65d5dc12469a3c8f",
    }.items():
        old = delta.bounds(kind, "v0.11.1")
        assert old == delta.BOUNDS[kind]
        cut, length = delta.bounds(kind, "v0.12.0")
        assert length == old[1] and cut < old[0]
        messages, tools = delta.initial(kind, cut)
        request = dict(payload(kind, messages, tools), user="increment-" + kind)
        assert fingerprint(request) == digest


def test_m1_collector_imports_from_packaged_dependencies_only(tmp_path):
    import base64
    import io
    import subprocess
    import tarfile

    import package_m1_inference as collector

    path = tmp_path / "enroll.sh"
    collector.package(path)
    encoded = (
        path.read_text()
        .removeprefix(collector.INSTALL)
        .removesuffix(collector.END)
    )
    with tarfile.open(fileobj=io.BytesIO(base64.b64decode(encoded))) as archive:
        archive.extractall(tmp_path, filter="data")
    subprocess.run(
        [
            sys.executable,
            "-ISB",
            "-c",
            """import sys
from pathlib import Path
sys.path[:0] = ["scripts", "deps"]
import httpx, signed_cohort, measure_mac_performance
from evoninfer import setup_runtime, datasets, weight_channels
from evoninfer.store import Store
httpx.Client(trust_env=False).close()
assert datasets.get(Store(Path("isolated.db")), "agent-tools")["cases"]
assert weight_channels.release_files()
assert Path(setup_runtime.__file__).resolve().is_relative_to(Path("deps").resolve())
assert not Path("deps/evoninfer/launcher.py").exists()
""",
        ],
        cwd=tmp_path,
        check=True,
    )


def test_installer_failure_preserves_category_without_log_content(tmp_path):
    from measure_release_site import startup_failure

    log = tmp_path / "service.log"
    log.write_bytes(
        b"EVON_LTS_STARTUP=exit\n"
        + b"x" * 17000
        + b"\nEVON_LTS_STARTUP=secret\n"
    )
    assert startup_failure(log, 1) == "gateway-exit"
    assert startup_failure(log, None) == "gateway-deadline"
    with log.open("ab") as stream:
        stream.write(b"EVON_LTS_STARTUP=preset\nprivate data")
    assert startup_failure(log, 1) == "worker-preset"


def test_foreground_receipt_requires_an_exact_allowed_phase(tmp_path):
    from measure_release_site import startup_failure

    log = tmp_path / "service.log"
    for label in (
        "configuration",
        "engine-budget",
        "owner-key",
        "local-state",
        "port-busy",
        "verification",
        "worker-launch",
        "memory-guard",
        "worker-cleanup",
        "cancelled",
        "runtime",
    ):
        log.write_bytes(
            b"EVON_LTS_STARTUP=exit\n"
            + f"EVON_GATEWAY_STARTUP={label}\n".encode()
            + b"EVON_GATEWAY_STARTUP=verification private data\n"
        )
        assert startup_failure(log, 1) == label
    for line in (
        b"EVON_GATEWAY_STARTUP=secret",
        b"prefix EVON_GATEWAY_STARTUP=owner-key",
    ):
        log.write_bytes(line)
        assert startup_failure(log, 1) == "gateway-exit"


def test_lts_runs_two_isolated_suites(monkeypatch, tmp_path):
    """Replay synthetic streams without launching either installed worker."""
    import plistlib
    from contextlib import contextmanager
    from copy import deepcopy

    import ci_cases
    import measure_mac_performance as runner

    record = dict(RECORD, tag="v0.12.0")
    raw = fixture(M2)
    engine = tmp_path / "Resources" / "local-engine"
    (tmp_path / "Info.plist").write_bytes(
        plistlib.dumps(
            dict(
                EvonSourceCommit=record["source"],
                CFBundleShortVersionString="0.12.0",
            )
        )
    )
    homes = []

    @contextmanager
    def serve(binary, weights, home, options):
        assert "--gguf-prefill" not in options
        assert binary == engine and not any(path.exists() for path in homes)
        assert home not in homes and not list(home.iterdir())
        homes.append(home)
        n = len(homes)

        class Connection:
            def credentials(self):
                return "http://127.0.0.1:1/v1", "test"

            def request(self, *args, **kwargs):
                return dict(
                    engine_profile=ci.PROFILE,
                    runtime_id=str(n) * 32,
                    memory_guard=dict(
                        blocked=False, limit_bytes=ci.LIMIT, peak_bytes=n
                    ),
                )

        yield Connection()

    def prime(client, body, row):
        row.update(raw["primer"])
        return row["text"], row["parts"]

    def cold(client, case, save):
        assert len(homes) == 1
        case["calls"] = cold_cases[case["kind"]]["calls"]
        case["passed"] = True

    def replay(client, body, row):
        assert len(homes) == 2
        row.update(next(streams))
        row["input_sha256"] = ci_cases.fingerprint(body)
        return row["text"], row["parts"]

    cold_cases = {case["kind"]: case for case in raw["cold"]}
    streams = (row for case in raw["warm"] for row in case["calls"])
    monkeypatch.setattr(runner, "serving", serve)
    monkeypatch.setattr(runner, "ask", prime)
    monkeypatch.setattr(runner, "run_case", cold)
    monkeypatch.setattr(ci_cases, "ask", replay)
    monkeypatch.setattr(
        runner, "sha256", lambda p: ci.WEIGHTS.get(p.name, record["sha256"])
    )
    host = raw["host"]
    probe = "\t".join(
        str(host[k]) for k in ("chip", "ram_bytes", "model", "macos", "build")
    )
    monkeypatch.setattr(
        runner.subprocess, "check_output", lambda *a, **kw: probe
    )
    times = iter((raw["measured_at"], raw["completed_at"]))
    monkeypatch.setattr(runner, "utc", lambda: next(times))
    output = tmp_path / "test.json"
    runner.collect(
        record, M2, tmp_path / "app.dmg", tmp_path, output, engine=engine
    )
    data = json.loads(output.read_bytes())
    assert len(homes) == 2 and ci.grade(record, M2, data)["peak_bytes"] == 2
    for role, limit in ((M1, 100), (M2, 50)):
        replay_data = deepcopy(data)
        replay_data["host"] = fixture(role)["host"]
        for case in replay_data["cold"]:
            case["calls"][0]["wall_s"] = limit
        at_limit = ci.grade(record, role, replay_data)["cases"]
        assert all(c["within_target"] for c in at_limit.values())
        assert all(c["cold_limit_s"] == limit for c in at_limit.values())
        replay_data["cold"][1]["calls"][0]["wall_s"] += 0.000001
        over = ci.grade(record, role, replay_data)["cases"]
        assert over["agent"]["within_target"]
        assert not over["code"]["within_target"]
        delta = replay_data["warm"][0]["calls"][-1]
        delta["wall_s"] = delta["output"] / 30
        assert not ci.grade(record, role, replay_data)["cases"]["agent"][
            "within_target"
        ]
    for change in (
        lambda d: d["warm_runtime"].update(runtime_id=d["runtime_id"]),
        lambda d: d["warm_runtime"]["guard"].update(blocked=True),
        lambda d: d["warm_runtime"]["primer"].update(cached=128),
        lambda d: d["warm_runtime"].update(
            primer_finished=d["primer_finished"]
        ),
        lambda d: d["warm"][0]["calls"][0].update(cached=128),
    ):
        invalid = deepcopy(data)
        change(invalid)
        with pytest.raises(ValueError):
            ci.grade(record, M2, invalid)


@pytest.mark.parametrize("miss", ["Installer", "Live"])
def test_release_target_miss_blocks_after_reports(monkeypatch, tmp_path, miss):
    import live_ci

    record = dict(RECORD, tag="v0.12.0")
    monkeypatch.setattr(ci, "current_release", lambda: record)

    def pair(source):
        machines = {}
        for role in (M1, M2):
            row = ci.grade(RECORD, role, fixture(role))
            for kind, case in row["cases"].items():
                case["cold_limit_s"] = ci.cold_limit_s(record["tag"], role)
                case["cold_s"] = case["cold_limit_s"]
                case["within_target"] = True
                if source == miss and role == M1 and kind == "code":
                    case["cold_s"] += 0.000001
                    case["within_target"] = False
            machines[role] = row
        return machines

    monkeypatch.setattr(
        ci, "collect", lambda r, rec: r.update(machines=pair("Installer"))
    )
    monkeypatch.setattr(live_ci, "verify", lambda *args: pair("Live"))
    live = tmp_path / "live.json"
    live.write_text(
        json.dumps(dict(cohort=["local"], head=record["source"], errors=[]))
    )
    with pytest.raises(ValueError, match="target was missed"):
        ci.generate(tmp_path, tag=record["tag"], live=live)
    result = json.loads((tmp_path / "performance.json").read_text())
    assert result["status"] == "BLOCKED"
    assert result["errors"][0].startswith(f"{miss} {M1} code")
    assert (
        set(result["machines"]) == set(result["installer_machines"]) == {M1, M2}
    )
    text = (tmp_path / "performance.md").read_text()
    assert "≤100 s" in text and "≤50 s" in text and "100.000001" in text


@pytest.mark.parametrize("tag", ["v0.11.1", "v0.12.0"])
def test_startup_probe_is_not_performance_evidence(monkeypatch, tmp_path, tag):
    import plistlib
    from contextlib import contextmanager

    import measure_mac_performance as runner

    from evoninfer import setup_runtime

    engine = tmp_path / "Resources" / "local-engine"
    (tmp_path / "Info.plist").write_bytes(
        plistlib.dumps(
            dict(
                EvonSourceCommit=RECORD["source"],
                CFBundleShortVersionString=tag[1:],
            )
        )
    )
    host = fixture(M2)["host"]
    line = "\t".join(
        str(host[k]) for k in ("chip", "ram_bytes", "model", "macos", "build")
    )
    checks = []

    @contextmanager
    def serve(binary, weights, home, options, *, startup):
        assert binary == engine and len(checks) == 2
        if tag == "v0.11.1":
            assert options[-2:] == ["--gguf-prefill", "cold-32k"]
        else:
            assert "--gguf-prefill" not in options
        assert options[options.index("--total-mib") + 1] == "12288"
        startup.update(reason="ready", elapsed_s=123)

        class Connection:
            def request(self, *a, **kw):
                return {"engine_profile": ci.PROFILE}

        yield Connection()

    monkeypatch.setattr(runner, "check_idle", lambda: checks.append(True))
    monkeypatch.setattr(runner, "serving", serve)
    monkeypatch.setattr(
        runner.subprocess, "check_output", lambda *a, **kw: line
    )
    monkeypatch.setattr(
        runner, "sha256", lambda p: ci.WEIGHTS.get(p.name, RECORD["sha256"])
    )
    monkeypatch.setattr(
        setup_runtime,
        "verify",
        lambda *a: dict(
            text="42",
            ttft_ms=145,
            tool_requests=2,
            peak_bytes=123,
            private="hidden",
        ),
    )
    output = tmp_path / "probe.json"
    runner.collect(
        dict(RECORD, tag=tag),
        M2,
        tmp_path / "image",
        tmp_path,
        output,
        engine=engine,
        startup_only=True,
    )
    data = json.loads(output.read_text())
    assert data["startup"]["verified"] and "private" not in data["startup"]
    with pytest.raises(ValueError):
        ci.grade(RECORD, M2, data)


@pytest.mark.parametrize(
    ("pressure", "gpu", "used"),
    [(1, 1, 1000), (2, 1, 1000), (1, 99, 1000), (1, 0, 11_000_000_000)],
)
def test_startup_defers_busy_mac(monkeypatch, pressure, gpu, used):
    import plistlib

    import measure_mac_performance as runner

    samples = iter(
        (
            str(pressure).encode(),
            plistlib.dumps(
                [
                    {
                        "PerformanceStatistics": {
                            "In use system memory": used,
                            "Device Utilization %": gpu,
                        }
                    }
                ]
            ),
        )
    )
    monkeypatch.setattr(
        runner.subprocess, "check_output", lambda *a, **kw: next(samples)
    )
    if (pressure, gpu, used) == (1, 1, 1000):
        runner.check_idle()
    else:
        with pytest.raises(ValueError, match="Mac busy"):
            runner.check_idle()


@pytest.mark.parametrize("exit_code", [None, 2])
def test_probe_retains_elapsed_and_distinguishes_gateway_failures(
    tmp_path, monkeypatch, exit_code
):
    from contextlib import nullcontext
    from types import SimpleNamespace

    import measure_release_site as site

    def refused(*args, **kwargs):
        raise ConnectionError("private details")

    def fake_server(command, env, log):
        log.write_text(
            "evoninfer: EvonWork LTS exited or timed out while preparing session prefixes.\n"
            if exit_code
            else "private details"
        )
        return nullcontext(SimpleNamespace(poll=lambda: exit_code))

    monkeypatch.setattr(site, "server", fake_server)
    monkeypatch.setattr(site.Connection, "request", refused)
    monkeypatch.setattr(
        site, "time", SimpleNamespace(monotonic=lambda: next(ticks))
    )
    ticks = iter([1, 231] if exit_code else [1, 272, 272])
    startup = {}
    with pytest.raises(RuntimeError, match="did not become ready"):
        with site.serving(tmp_path, tmp_path, tmp_path, startup=startup):
            pytest.fail("failed probe became ready")
    assert startup == dict(
        reason="worker-exit-or-deadline" if exit_code else "gateway-deadline",
        elapsed_s=230 if exit_code else 271,
        exit_code=exit_code,
    )


def test_gateway_hardware_failure_is_redacted(tmp_path):
    from measure_release_site import startup_failure

    log = tmp_path / "service.log"
    log.write_text(
        "evoninfer: This LTS needs Apple silicon with Metal and at least 16 GiB of memory.\nexample private diagnostic\n"
    )
    assert startup_failure(log, 2) == "hardware-detection"
