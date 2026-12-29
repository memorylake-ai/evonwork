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
import threading
import time

from evoninfer import config, request_options, structured
from evoninfer.engine import lts, signed_iq1
from evoninfer.engine.admission import GatewayGate
from evoninfer.engine.completions import collect
from evoninfer.http import RequestError
from evoninfer.memory import MemoryGuard, footprint


def check_contract(health, status):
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
        or status.get("enabled") is not True
        or status.get("registered_adapters") != ["evonwork"]
        or status.get("configured_cartridges") != 5
        or status.get("pinned_cartridges", 0) < 4
        or status.get("nvme_entries", 0) < 4
    ):
        raise ValueError(
            "The bundled engine failed its EvonWork LTS readiness check."
        )


def executable():
    """Require the reviewed upstream digest or its signed desktop bundle."""
    binary = config.build_dir() / "evonmaxinfer" / lts.BINARY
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
                'anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio"',
                app,
            ],
            check=True,
            timeout=45,
        )
    return binary


def arguments(binary, model, context, port, directory):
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
        "--ttft-cache-dir",
        directory,
    ]


class Worker:
    """Own a private loopback worker and its scoped admin credential."""

    def __init__(self, model, context):
        directory = config.state_dir() / (
            "ttft-" + lts.CONTRACT + "-" + model.parent.name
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
            arguments(binary, model, context, self.port, directory),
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
    def request(self, route, payload=None, *, fit=False):
        connection = http.client.HTTPConnection(
            "127.0.0.1", self.port, timeout=5 if payload is None else 300
        )
        headers = {
            "Content-Type": "application/json",
            "Authorization": "Bearer " + self.token,
        }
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

    def ready(self):
        deadline = time.monotonic() + 240
        while self.process.poll() is None and time.monotonic() < deadline:
            try:
                health = self.read("/health")
            except (ConnectionRefusedError, TimeoutError):
                time.sleep(0.1)
                continue
            self.ttft = self.read("/v1/ttft/status")
            check_contract(health, self.ttft)
            return
        raise OSError(
            "EvonWork LTS exited or timed out while preparing session prefixes."
        )

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()


class ActiveCoreGuard(MemoryGuard):
    """Charge mapped expert bytes in addition to the process footprints."""

    def _sample(self):
        with self._sample_lock:
            process = getattr(self.backend.native, "process", None)
            if process is None or process.poll() is not None:
                self.last_total = footprint(os.getpid())
                return None, self.last_total
            host = footprint(os.getpid())
            worker = footprint(process.pid)
            if host is None or worker is None:
                self.last_total = None
                return process, None
            self.last_total = host + worker + self.backend.mapped_expert_bytes
            self.peak = max(self.peak, self.last_total)
            return process, self.last_total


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
        self.guard = ActiveCoreGuard(
            self, profile["engine_limit_bytes"], profile["idle_seconds"]
        )
        self.guard.weight_bytes = self.mapped_expert_bytes

    def worker(self):
        with self.lock:
            if self.native is None or self.native.process.poll() is not None:
                release = self.profile["weight_release"]
                self.native = signed_iq1.admit(
                    self.model.parent,
                    lambda path: Worker(path, self.context),
                    release,
                )
                self.native.verified_weight_release = release
                self.worker_starts += 1
            return self.native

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
        # Preserve the gateway's tool-result format guidance for API clients
        # without a system prompt. Never rewrite a Work persona or its tools.
        messages = request["messages"]
        if messages[-1]["role"] == "tool" and not any(
            m["role"] == "system" for m in messages
        ):
            request["messages"] = [
                dict(
                    role="system",
                    content=(
                        "Follow the requested output format exactly. When the user requests only JSON, "
                        "return the JSON value directly without Markdown fences or a preamble. "
                        "Use tool results for facts returned by tools."
                    ),
                ),
                *messages,
            ]
        request.setdefault("temperature", 0)
        return (
            request,
            None,
            payload.get("nanoattention_options", {}).get(
                "fit_output_to_context"
            )
            is True,
        )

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
            wire.pop("response_format", None)
            if constrained:
                instruction = "Output exactly one JSON object without Markdown or commentary."
                if schema is not None:
                    instruction += (
                        " Match this JSON Schema exactly: "
                        + json.dumps(
                            schema, ensure_ascii=False, separators=(",", ":")
                        )
                    )
                messages = list(request["messages"])
                if messages[0]["role"] == "system" and isinstance(
                    messages[0].get("content"), str
                ):
                    messages[0] = dict(
                        messages[0],
                        content=messages[0]["content"] + "\n\n" + instruction,
                    )
                else:
                    messages.insert(0, dict(role="system", content=instruction))
                wire.update(messages=messages, reasoning_effort="off")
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
