"""Reviewed local execution providers shared by planning and actual startup."""

import dataclasses
from collections.abc import Callable

from evoninfer import paged_model
from evoninfer.engine import lts
from evoninfer.memory import MIB, effective_limit


@dataclasses.dataclass(frozen=True)
class Device:
    """Inputs to a provider probe. Chip names alone never enable instructions."""

    host: dict
    budget: int
    native: bool
    paged: bool
    sparse: bool

    @property
    def metal(self):
        return paged_model.metal_available(self.host)


@dataclasses.dataclass(frozen=True)
class Provider:
    """A reviewed adapter can own one hardware tier or span several."""

    name: str
    variants: tuple[str, ...]
    probe: Callable[[Device, str], bool]
    build: Callable | None
    describe: Callable[[Device, dict], str] | None


def supported(host):
    """Let the LTS select its chip profile and require the normal startup probe."""
    return (
        paged_model.metal_available(host)
        and (host.get("ram_bytes") or 0) >= 16 << 30
    )


def build(args, profile):
    """Validate a profile before allocating resources."""
    from pathlib import Path

    from evoninfer import frozen_pack, hardware
    from evoninfer.engine.maxinfer import Backend

    host = hardware.identity()
    if not supported(host):
        raise ValueError(
            "This LTS needs Apple silicon with Metal and at least 16 GiB of memory."
        )
    total = effective_limit(profile["total_mib"], host["ram_bytes"])
    if (
        min(total, profile.get("metal_limit_mib", 0) * MIB or total) < 12 << 30
        or host["ram_bytes"] - total < 4 << 30
    ):
        raise ValueError(
            "Allow 12 GiB for MemoryLake-Agent-IQ1 and leave 4 GiB for macOS."
        )
    release = getattr(args, "gguf_release", None)
    if (
        release != "iq1-research-v1"
        or not getattr(args, "gguf", None)
        or Path(args.gguf).name != release
        or getattr(args, "gguf_variant", None)
        not in (None, paged_model.VARIANT)
        or any(
            getattr(args, k, None)
            for k in (
                "gguf_cpu",
                "gguf_draft",
                "gguf_recirculation",
                "qwen4_m2max_bundle",
            )
        )
        or getattr(args, "engine_provider", None) not in (None, MAX.name)
    ):
        raise ValueError(
            "Choose MemoryLake-Agent-IQ1 in Model setup for the EvonWork LTS engine."
        )
    if profile["slots"] != 1:
        raise ValueError(
            "Work session acceleration requires one conversation slot."
        )
    return Backend(
        Path(args.gguf) / frozen_pack.FIRST,
        dict(
            profile,
            dflash=False,
            agent_profile="default",
            kernel="EvonMaxInfer Metal",
            engine_provider=MAX.name,
            engine_version=lts.TAG,
            disk_backed=True,
            engine_limit_bytes=12 << 30,
            gguf_variant=paged_model.VARIANT,
            weight_release=release,
            persistent_prefix=True,
            ttft_presets=["evonwork"],
        ),
    )


MAX = Provider(
    "evonmaxinfer",
    (paged_model.VARIANT,),
    lambda device, variant: (
        device.paged and device.budget >= 12 << 30 and supported(device.host)
    ),
    build,
    lambda device, profile: "EvonMaxInfer · Metal",
)
REGISTRY = {MAX.name: MAX}

# Older performance journals import this descriptor for offline replay. It is
# never registered, and has no launcher or code from the old native worker.
PAGED = Provider("llama-cpp", (), lambda *_: False, None, None)


def select(profile, device):
    """Choose only a qualified device and weight combination."""
    if profile["variant"] in MAX.variants and MAX.probe(
        device, profile["variant"]
    ):
        return MAX
    return None


def restart_limits(profile):
    """Report the running provider's window to both Settings and restart."""
    if isinstance(profile, dict) and profile.get("engine_provider") == MAX.name:
        return dict(min_context=128, max_context=65536, slots=1)
    return paged_model.restart_limits(profile)
