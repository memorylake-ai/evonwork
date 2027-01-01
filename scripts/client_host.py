"""Entry point frozen into the self-contained desktop console sidecar."""

import sys
from importlib import import_module
from importlib.machinery import EXTENSION_SUFFIXES
from pathlib import Path

from evoninfer.cli import main


def check_gateway_runtime():
    """Require signed-in-place native modules when testing the packaged host."""
    runtime = Path(sys.executable).resolve().parent / "client-runtime"
    if runtime.is_symlink() or Path(sys._MEIPASS).resolve() != runtime:
        raise RuntimeError("Expected the packaged desktop runtime")
    import_module("evoninfer.bot_gateway")
    for name in (
        "aiohttp._http_parser",
        "aiohttp._http_writer",
        "aiohttp._websocket.mask",
        "aiohttp._websocket.reader_c",
        "frozenlist._frozenlist",
        "multidict._multidict",
        "propcache._helpers_c",
        "yarl._quoting_c",
    ):
        module = sys.modules.get(name)
        if (
            not module
            or not module.__file__.endswith(tuple(EXTENSION_SUFFIXES))
            or not Path(module.__file__)
            .resolve(strict=True)
            .is_relative_to(runtime)
        ):
            raise RuntimeError(f"Missing packaged Work extension: {name}")


if __name__ == "__main__":
    if getattr(sys, "frozen", False) and sys.argv[1:] == ["selftest"]:
        check_gateway_runtime()
    raise SystemExit(main())
