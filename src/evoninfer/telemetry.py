"""Record one redacted, atomic performance sample per authorized API call."""

import contextlib
import contextvars
import math
import re
import time
import uuid

from evoninfer.store import now_ms

GAUGES = set(
    """metal_allocated_bytes metal_recommended_bytes resident_slots admission_capacity
kv_allocated_bytes kv_valid_bytes prefix_storage_bytes prefix_budget_bytes prefix_disk_bytes
prefix_disk_limit parked_ring_bytes shared_arena_bytes shared_ring_workspace_bytes
qwen4_m2max_archive_hits qwen4_m2max_archive_misses qwen4_m2max_embedded""".split()
)
COUNTERS = set(
    """reused_prefix_tokens new_prefill_tokens prefill_seconds decode_seconds
speculative_batches speculative_proposed speculative_accepted draft_gpu_seconds verify_gpu_seconds
hint_rounds hint_accepted lookup_rounds lookup_accepted static_prefix_reused prefix_disk_tokens
prefix_disk_reads prefix_disk_read_bytes prefix_disk_writes prefix_disk_failures prefix_evictions
json_repair tool_repair json_fence_removed native_attempts numerical_retries failed_attempt_ms prefix_budget_skips admission_peak admission_rejected session_slot effective_max_tokens cache_after""".split()
)


ACTIVE = contextvars.ContextVar("evoninfer_measurement", default=None)

# Store provenance only. Never retain the token ID or text, even in memory.
TOKEN_SOURCES = {
    "target": "T",
    "draft": "D",
    "lookup": "L",
    "hint": "H",
    "history": "C",
    "forced": "F",
}
PATH_LIMIT = 64


def clock():
    """Use the same Darwin monotonic clock as the native timer."""
    return time.clock_gettime(time.CLOCK_MONOTONIC)


def native_phases(reply):
    """Capture measured native boundaries on the same host monotonic clock."""
    active = ACTIVE.get()
    if active is None:
        return
    for phase in ("prefill", "decode"):
        start = reply.get(phase + "_started")
        duration = reply.get(phase + "_seconds")
        if (
            type(start) in (int, float)
            and type(duration) in (int, float)
            and duration >= 0
        ):
            active.interval(phase, start, start + duration)


def _phase_times(row, request_id, answer):
    """Correlate the LTS phase clocks independently of optional token labels."""
    usage = answer["usage"]
    if row.get("request_id") != request_id:
        return
    for field in ("prompt_tokens", "completion_tokens"):
        count = usage.get(field)
        if (
            type(count) is not int
            or count < 0
            or type(row.get(field)) is not int
            or row[field] != count
        ):
            return
    # The pinned single-request MTP path reports pf.prefill_ms as ttft_ms.
    # This excludes transport and is distinct from client first-visible latency.
    for key, dest in (
        ("ttft_ms", "prefill_seconds"),
        ("decode_ms", "decode_seconds"),
    ):
        value = row.get(key)
        if (
            type(value) in (int, float)
            and 0 <= value < 86400000
            and math.isfinite(value)
        ):
            answer["nanoattention"][dest] = value / 1000


class Measurement:
    """Measure request phases on a monotonic clock; absent counters stay absent."""

    def __init__(self, route):
        self.start = clock()
        self.data = {
            "id": "req_" + uuid.uuid4().hex,
            "time": now_ms(),
            "route": route,
            "native": {},
        }
        self.enabled = False
        self.target_only = False
        self.phase = "receiving"
        self.slot = None
        self.progress = None

    def committed(self, source, experts=None):
        """Publish the count and both aligned paths as one immutable snapshot."""
        count, path, routes = self.progress or (0, "", ())
        code = (
            TOKEN_SOURCES.get(source, "?") if isinstance(source, str) else "?"
        )
        row = None
        if (
            isinstance(experts, list)
            and len(experts) == 8
            and all(type(e) is int and 0 <= e < 256 for e in experts)
            and len(set(experts)) == 8
        ):
            row = tuple(experts)
        self.progress = (
            count + 1,
            (path + code)[-PATH_LIMIT:],
            (routes + (row,))[-PATH_LIMIT:],
        )

    @staticmethod
    def _paths(progress):
        _, path, routes = progress
        result = {"token_path": path}
        if any(routes):
            result["expert_path"] = routes
        return result

    def snapshot(self):
        """Return only fields safe for the live console, including during queueing."""
        progress = self.progress or (None, "", ())
        return {
            "id": self.data["id"],
            "phase": self.phase,
            "elapsed_ms": self.ms(),
            "queue_ms": self.data.get("queue_ms"),
            "slot": self.slot,
            "committed": progress[0],
            **self._paths(progress),
        }

    def ms(self):
        return round((clock() - self.start) * 1000, 3)

    def interval(self, name, start, end):
        if (
            not self.enabled
            or not self.start <= start <= end <= clock() + 0.001
        ):
            return
        intervals = self.data.setdefault("spans", [])
        if len(intervals) < 2048:
            intervals.append(
                {
                    "phase": name,
                    "start_ms": round((start - self.start) * 1000, 3),
                    "end_ms": round((end - self.start) * 1000, 3),
                }
            )

    @contextlib.contextmanager
    def span(self, name):
        if not self.enabled:
            yield
            return
        begin = clock()
        previous = self.phase
        self.phase = name
        try:
            yield
        finally:
            self.phase = previous
            self.interval(name, begin, clock())

    def execute(self, backend, plan):
        token = ACTIVE.set(self if self.enabled else None)
        try:
            with self.span("inference"):
                return backend.execute(plan)
        finally:
            ACTIVE.reset(token)

    def engine_provenance(self, worker, request_id, answer):
        """Correlate bounded source labels only. A missing trace cannot replay a completed action."""
        self.data["provenance_status"] = "unavailable"
        if not isinstance(request_id, str) or not re.fullmatch(
            r"evon-[0-9]{1,20}", request_id
        ):
            return
        try:
            row = worker.read(f"/v1/requests/{request_id}/provenance")
            _phase_times(row, request_id, answer)
            count = answer["usage"]["completion_tokens"]
            path = row["token_path"]
            mode = row["decode_mode"]
            accepted = row["speculative_accepted"]
            proposed = row["speculative_proposed"]
            # v0.1.25 counts accepted EOS before recording visible sources
            # (evon-metal/src/engine.rs, generate_mtp_verify). Never credit
            # this possible terminal token as a draft in the visible output.
            terminal = int(
                mode == "target_plus_mtp"
                and row.get("finish_reason") == "stop"
                and answer["choices"][0]["finish_reason"] == "stop"
            )
            if not (
                row["request_id"] == request_id
                and mode in ("target_only", "target_plus_mtp")
                and (not self.target_only or mode == "target_only")
                and type(count) is int
                and count >= 0
                and count == row["completion_tokens"] == row["sources_total"]
                and row["sources_truncated"] is (count > 256)
                and isinstance(path, str)
                and len(path) == min(count, 256)
                and set(path) <= set("TDF")
                and path
                == "".join(
                    TOKEN_SOURCES.get(x, "?") for x in row["ordered_sources"]
                )
                and type(accepted) is int
                and type(proposed) is int
                and 0 <= accepted <= min(count + terminal, proposed)
                and path.count("D")
                <= accepted
                <= path.count("D") + count - len(path) + terminal
                and (mode != "target_only" or accepted == 0)
                and row["lookup_status"] == "unsupported"
                and row["lookup_accepted"] is None
                and row["expert_routing_status"] == "unavailable_gpu_resident"
                and row["expert_path"] is None
            ):
                return
            self.data.update(
                provenance_status="verified",
                engine_request_id=request_id,
                decode_mode=mode,
                lookup_status=row["lookup_status"],
                expert_routing_status=row["expert_routing_status"],
                sources_truncated=row["sources_truncated"],
                token_path=path[-PATH_LIMIT:],
                engine_sources=path,
            )
            answer["nanoattention"].update(
                speculative_proposed=proposed, speculative_accepted=accepted
            )
        except Exception:
            # Diagnostics are best effort. Qualification rejects any unverified trace.
            return

    def attach(self, result):
        self.data["native"] = {
            key: value
            for key, value in result.get("nanoattention", {}).items()
            if key in GAUGES | COUNTERS
            and type(value) in (int, float)
            and math.isfinite(value)
        }
        draft_policy = result.get("nanoattention", {}).get("draft_policy")
        if draft_policy in (
            "adaptive",
            "memory-pressure",
            "low-acceptance",
            "explicit-or-tool",
        ):
            self.data["draft_policy"] = draft_policy
        usage = result.get("usage", {})
        self.data["input_tokens"] = usage.get("prompt_tokens", 0)
        self.data["output_tokens"] = usage.get("completion_tokens", 0)
        if self.progress and self.progress[0] == self.data["output_tokens"]:
            self.data.update(self._paths(self.progress))
        self.data["finish"] = result["choices"][0]["finish_reason"]
        seconds = self.data["native"].get("decode_seconds")
        if seconds and seconds > 0:
            self.data["decode_tps"] = round(
                self.data["output_tokens"] / seconds, 2
            )

    def finish(self, store, status, runtime_id=None):
        self.data.update(status=status, total_ms=self.ms())
        gauges = {k: v for k, v in self.data["native"].items() if k in GAUGES}
        if gauges:
            store.set(
                "native",
                dict(gauges, sampled_at=now_ms(), runtime_id=runtime_id),
            )
        if self.enabled:
            store.record("traces", self.data)
