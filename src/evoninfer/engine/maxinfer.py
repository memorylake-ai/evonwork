"""Private, authenticated evonwork-v1 transport. No model code runs in the client."""

import contextlib
import hashlib
import http.client
import json
import os
import secrets
import socket
import stat
import subprocess
import sys
import threading
import time

from evoninfer import (
    config,
    request_options,
    structured,
    telemetry,
    weight_channels,
)
from evoninfer.engine import lts, signed_iq1
from evoninfer.engine.admission import GatewayGate
from evoninfer.engine.completions import collect
from evoninfer.http import RequestError
from evoninfer.memory import MemoryGuard


def cache_sample(status):
    """Publish only measured counters, never paths, keys or adapter metadata."""
    counters = {
        key: status[key]
        for key in (
            "configured_cartridges",
            "pinned_cartridges",
            "nvme_entries",
            "nvme_bytes",
            "max_ssd_bytes",
            "cache_hits_total",
            "cached_tokens_total",
        )
        if type(status.get(key)) is int and 0 <= status[key] < 2**53
    }
    warmup = status.get("startup_warmup_ms")
    if type(warmup) in (int, float) and 0 <= warmup < 2**53:
        counters["startup_warmup_ms"] = warmup
    return dict(counters, sampled_at=time.time_ns() // 1_000_000)


def _work_presets_ready(status):
    """Verify the bundled Work schema and its session variant before serving."""
    base = "evonwork-desktop-standard-40-low"
    session = "evonwork-desktop-standard-40-session-low"
    ids = status.get("cartridge_ids")
    fixtures = status.get("cartridge_fixture_sha256")
    return (
        status.get("warmup_ready") is True
        and type(status.get("effective_slots")) is int
        and status["effective_slots"] == 1
        and isinstance(ids, list)
        and len(ids) == status.get("configured_cartridges") == 11
        and all(isinstance(key, str) and key for key in ids)
        and len(set(ids)) == len(ids)
        and base in ids
        and session in ids
        and isinstance(fixtures, dict)
        and fixtures.get(base)
        == hashlib.sha256(
            (config.DATA / "work-standard.json").read_bytes()
        ).hexdigest()
        and all(
            type(status.get(key)) is int and status[key] >= 10
            for key in ("pinned_cartridges", "nvme_entries")
        )
    )


def check_contract(health, status, disk_mib):
    """Reject mismatched or inactive workers before sending user data."""
    expected = dict(
        status="ok",
        model=config.MODEL,
        version=lts.TAG[1:-4],
        contract_version=lts.CONTRACT,
        release_channel="lts",
        backend="native-metal",
        active_core_limit_gib=12,
    )
    if (
        any(health.get(k) != v for k, v in expected.items())
        or any(
            health.get(k) is not True
            for k in ("lts", "auth_enabled", "native_tool_calling")
        )
        or health.get("concurrency", {}).get("max_concurrent") != 1
        or status.get("max_ssd_bytes") != disk_mib << 20
        or status.get("enabled") is not True
        or status.get("registered_adapters") != ["evonwork"]
        or not _work_presets_ready(status)
        or health.get("weights_manifest", {}).get("manifest_sha256")
        != lts.MANIFEST_SHA
        or health.get("weights_manifest", {}).get("package_id") != lts.WEIGHTS
        or health.get("request_provenance", {}).get("enabled") is not True
        or any(
            health.get("structured_output", {}).get(key) is not True
            for key in (
                "enabled",
                "json_object",
                "json_schema",
                "constrained_decoding",
                "independent_verifier",
            )
        )
    ):
        raise ValueError(
            "The bundled engine failed its EvonWork LTS readiness check."
        )


def executable():
    """Require the reviewed upstream digest or its signed desktop bundle."""
    binary = config.build_dir() / "evonmaxinfer" / lts.BINARY
    return verify_executable(binary)


def verify_executable(binary):
    """Use the same runtime trust check at packaging and at launch."""
    if (
        not binary.is_file()
        or binary.is_symlink()
        or not os.access(binary, os.X_OK)
    ):
        raise ValueError(
            "Missing EvonWork LTS runtime. Reinstall the application."
        )
    if lts.sha(binary) != lts.BINARY_SHA:
        # Developer ID signing changes the executable digest. Verify the entire
        # containing app, including its signed pin and resource envelope.
        app = binary.parents[5]
        if (
            app.suffix != ".app"
            or binary.resolve()
            != app.resolve()
            / "Contents/Resources/local-engine/libexec/evonmaxinfer"
            / lts.BINARY
        ):
            raise ValueError("Unrecognized engine binary.")
        subprocess.run(
            [
                "/usr/bin/codesign",
                "--verify",
                "--strict",
                "--deep",
                "-R",
                '=anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio"',
                app,
            ],
            check=True,
            timeout=45,
        )
    return binary


def arguments(binary, model, context, port, directory, disk_mib):
    """Select the Work preset and one eager execution slot."""
    return [
        binary,
        "--host",
        "127.0.0.1",
        "--port",
        str(port),
        "--model-dir",
        model.parent,
        "--model",
        config.MODEL,
        "--max-ctx",
        str(context),
        "--max-concurrent",
        "1",
        "--ttft-presets",
        "evonwork",
        "--ttft-ssd-gb",
        str(disk_mib / 1024),
        "--ttft-cache-dir",
        directory,
    ]


class Worker:
    """Own a private loopback worker and its scoped admin credential."""

    def __init__(self, model, context, disk_mib):
        self.disk_mib = disk_mib
        self.sample_lock = threading.Lock()
        directory = config.state_dir() / (
            "ttft-" + lts.TAG + "-" + lts.CONTRACT + "-" + model.parent.name
        )
        directory.mkdir(mode=0o700, exist_ok=True)
        info = directory.lstat()
        if (
            not stat.S_ISDIR(info.st_mode)
            or info.st_uid != os.getuid()
            or info.st_mode & 0o077
        ):
            raise ValueError("The engine needs a private cache directory.")
        binary = executable()
        self.token = secrets.token_hex(32)
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            self.port = listener.getsockname()[1]
        self.process = subprocess.Popen(
            arguments(binary, model, context, self.port, directory, disk_mib),
            env=dict(
                HOME=str(directory),
                PATH="/usr/bin:/bin",
                EVON_ADMIN_KEY=self.token,
            ),
            cwd=directory,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

    @contextlib.contextmanager
    def request(self, route, payload=None, *, fit=False, timeout=5):
        connection = http.client.HTTPConnection(
            "127.0.0.1", self.port, timeout=timeout if payload is None else 300
        )
        headers = {
            "Content-Type": "application/json",
            "Authorization": "Bearer " + self.token,
        }
        trace = telemetry.ACTIVE.get()
        if payload is not None and trace is not None:
            headers["X-Evon-Diagnostics"] = "1"
            if trace.target_only:
                headers["X-Evon-Decode-Mode"] = "target_only"
        if fit:
            headers["X-EvonInfer-Fit-Output"] = "1"
        with contextlib.closing(connection):
            if self.process.poll() is not None:
                raise OSError("The private engine exited.")
            connection.request(
                "GET" if payload is None else "POST",
                route,
                None
                if payload is None
                else json.dumps(payload, ensure_ascii=False).encode(),
                headers,
            )
            response = connection.getresponse()
            if response.status != 200:
                error = json.loads(response.read(32768)).get("error", {})
                raise RequestError(
                    str(error.get("message", "Engine request failed."))[:1000],
                    response.status,
                    error.get("code") or "engine_request",
                )
            yield response

    def read(self, route):
        with self.request(route) as response:
            return json.loads(response.read(65536))

    def cache_status(self, idle):
        """Never queue a diagnostic behind a generation or another refresh."""
        if (
            idle
            and time.monotonic() - self.sample_time >= 2
            and self.sample_lock.acquire(False)
        ):
            try:
                self.sample_time = time.monotonic()
                with self.request("/v1/ttft/status", timeout=0.25) as response:
                    status = json.loads(response.read(65536))
                if (
                    isinstance(status, dict)
                    and status.get("max_ssd_bytes") == self.disk_mib << 20
                ):
                    self.ttft = cache_sample(status)
            except (ValueError, OSError, http.client.HTTPException):
                # Keep the timestamp of the last successful measurement.
                pass
            finally:
                self.sample_lock.release()
        return self.ttft.copy()

    def ready(self):
        deadline = time.monotonic() + 240
        phase = "health"
        try:
            while time.monotonic() < deadline:
                if self.process.poll() is not None:
                    raise OSError("The LTS worker stopped before readiness.")
                try:
                    health = self.read("/health")
                except (ConnectionRefusedError, TimeoutError):
                    time.sleep(0.1)
                    continue
                phase = "preset"
                status = self.read("/v1/ttft/status")
                check_contract(health, status, self.disk_mib)
                self.ttft = cache_sample(status)
                self.sample_time = time.monotonic()
                phase = "manifest"
                weight_channels.check_engine_manifest(
                    self.read("/v1/weights/manifest")
                )
                return
            phase = "deadline"
            raise TimeoutError("The LTS worker missed the startup deadline.")
        except Exception:
            if self.process.poll() is not None:
                phase = "exit"
            # The smoke test consumes only these fixed labels, never engine logs.
            print(f"EVON_LTS_STARTUP={phase}", file=sys.stderr, flush=True)
            raise

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()


class Backend:
    """Adapt authenticated completions to the EvonWork gateway."""

    def __init__(self, model, profile):
        self.model, self.profile = model, profile
        self.context, self.maximum, self.effort = (
            profile["context"],
            profile["max_tokens"],
            profile["effort"],
        )
        self.gate = GatewayGate(15)
        self.lock = threading.RLock()
        self.native = None
        self.active = False
        self.memory = {}
        self.worker_starts = self.failures = 0
        self.mapped_expert_bytes = model.stat().st_size
        self.include_resident = True
        self.guard = MemoryGuard(
            self, profile["engine_limit_bytes"], profile["idle_seconds"]
        )
        self.guard.weight_bytes = self.mapped_expert_bytes

    def worker(self):
        with self.lock:
            if self.native is None or self.native.process.poll() is not None:
                release = self.profile["weight_release"]
                self.native = signed_iq1.admit(
                    self.model.parent,
                    lambda path: Worker(
                        path, self.context, self.profile["disk_mib"]
                    ),
                    release,
                )
                self.native.verified_weight_release = release
                self.worker_starts += 1
            return self.native

    def prefix_snapshot(self):
        """Keep Work's local scope stable across idle unloads, without stale readings."""
        policy = dict(enabled=self.profile.get("persistent_prefix") is True)
        worker = self.native
        if worker is None or worker.process.poll() is not None:
            return policy
        sample = worker.cache_status(
            not self.active and not self.gate.outstanding()
        )
        if worker is not self.native or worker.process.poll() is not None:
            return policy
        return policy | sample

    def prepare_scoped(self, payload, application_id):
        _, _, budget, effort = request_options.validate_qwen4_options(
            structured.adapter_payload(payload), self.maximum, self.effort
        )
        scope = json.dumps(
            [
                application_id,
                payload.get("user"),
                payload.get("prompt_cache_key"),
            ],
            separators=(",", ":"),
        )
        request = {
            k: payload[k]
            for k in (
                "messages",
                "tools",
                "tool_choice",
                "parallel_tool_calls",
                "response_format",
                "temperature",
                "top_p",
                "stop",
            )
            if k in payload
        }
        request.update(
            model=config.MODEL,
            max_tokens=budget,
            reasoning_effort=effort,
            stream=True,
            stream_options=dict(include_usage=True),
            prompt_cache_key=hashlib.sha256(scope.encode()).hexdigest(),
        )
        request.setdefault("temperature", 0)
        options = payload.get("nanoattention_options", {})
        fit = options.get("fit_output_to_context") is True
        if (
            fit
            and effort == "low"
            and options.get("work_brief_explanation") is True
            and len(request.get("tools") or []) == 40
            and request.get("tool_choice", "auto") == "auto"
            and not request.get("response_format")
        ):
            # Keep the warmed low-effort template and the full answer allowance.
            # Never forward arbitrary client-provided template arguments.
            request["chat_template_kwargs"] = {"reasoning_budget": 8}
        return request, None, fit

    def prepare(self, payload):
        return self.prepare_scoped(payload, None)

    def stream_plan(self, plan, emit):
        return plan[0], emit, plan[2]

    def execute(self, plan):
        request, emit, fit = plan
        with self.lock:
            self.active = True
        try:
            worker = self.worker()
            schema = structured.schema(request)
            constrained = request.get("response_format", {}).get("type") in (
                "json_object",
                "json_schema",
            )
            wire = dict(request)
            if not constrained:
                wire.pop("response_format", None)
            if request.get("tool_choice") == "none":
                wire.pop("tools", None)
            with worker.request(
                "/v1/chat/completions", wire, fit=fit
            ) as response:
                answer = collect(
                    response,
                    None if constrained else emit,
                    constrained=constrained,
                    disabled=request.get("tool_choice") == "none",
                    single=request.get("parallel_tool_calls") is False,
                )
                trace = telemetry.ACTIVE.get()
                if trace is not None:
                    trace.engine_provenance(
                        worker, response.getheader("x-request-id"), answer
                    )
            if constrained:
                structured.verify_result(answer, schema)
                if answer["choices"][0]["finish_reason"] != "stop":
                    raise RequestError(
                        "The engine truncated the JSON answer.",
                        502,
                        "structured_output_invalid",
                    )
            return answer
        except BaseException:
            self.failures += 1
            raise
        finally:
            with self.lock:
                self.active = False

    def unload_if_idle(self, graceful=True):
        with self.lock:
            if self.active or self.gate.outstanding():
                return False
            self.close()
            return True

    def close(self):
        with self.lock:
            if self.native:
                self.native.close()
                self.native = None

    abort = close
