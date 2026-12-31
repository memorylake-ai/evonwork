"""Admit signed IQ1 revisions without modifying the frozen stock decoder."""

import fcntl
import hashlib
import os
import subprocess
from contextlib import ExitStack
from pathlib import Path

from evoninfer import (
    frozen_import as installer,
)
from evoninfer import (
    frozen_pack as pack,
)
from evoninfer import (
    frozen_reader,
    weight_channels,
    weight_install,
)


def admit(destination, factory, release):
    """Return a ready private worker or close it before any request is admitted.

    The factory takes the first GGUF path and owns constructor failure cleanup.
    The caller owns an admitted worker. Repeat the checks after every restart.
    """
    path = Path(destination).absolute()
    item = weight_channels.entry(release)
    if path.name != release:
        raise ValueError("Unexpected model release directory.")
    expected = weight_channels.contract(item)
    manifest = weight_install.manifest(item)
    with ExitStack() as stack:
        parent = stack.enter_context(installer._directory(path.parent))
        fcntl.flock(parent, fcntl.LOCK_SH | fcntl.LOCK_NB)
        folder = stack.enter_context(installer._directory(path))
        info = os.fstat(folder)
        if info.st_uid != os.getuid() or info.st_mode & 0o077:
            raise ValueError("Expected a private IQ1 installation.")
        marker = installer.MARKER
        files = {
            marker: frozen_reader._open(stack, folder, marker, len(manifest))
        }
        if os.pread(files[marker][0], len(manifest), 0) != manifest:
            raise ValueError("Invalid IQ1 installation manifest.")
        for name, (size, digest) in (
            (pack.FIRST, expected[0]),
            (pack.SECOND, expected[1]),
        ):
            fd, stamp = frozen_reader._open(stack, folder, name, size)
            files[name] = (fd, stamp)
            with os.fdopen(fd, "rb", closefd=False) as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                    raise ValueError(
                        "IQ1 verification failed. Reinstall the model in a new folder."
                    )

        def unchanged():
            if (
                not os.path.samestat(os.fstat(parent), path.parent.lstat())
                or frozen_reader._stamp(path.lstat())
                != frozen_reader._stamp(info)
                or set(os.listdir(folder)) != set(files)
                or any(
                    frozen_reader._stamp(os.fstat(fd)) != stamp
                    or frozen_reader._stamp((path / name).lstat()) != stamp
                    for name, (fd, stamp) in files.items()
                )
            ):
                raise OSError("IQ1 installation changed during reader startup.")

        unchanged()
        worker = factory(path / pack.FIRST)
        try:
            worker.ready()
            process = worker.process
            if process.poll() is not None:
                raise OSError("IQ1 reader stopped during startup.")
            # ADR-001 maps the expert shard and uses pread on the n-gram shard.
            mapped, opened = _shards(process.pid)
            if (
                files[pack.FIRST][1][:2] not in mapped
                or files[pack.SECOND][1][:2] not in opened
            ):
                raise OSError("Engine did not open both verified IQ1 shards.")
            unchanged()
            if process.poll() is not None:
                raise OSError("IQ1 reader stopped during verification.")
            return worker
        except BaseException:
            worker.close()
            raise


def _shards(pid):
    """Read mapping and descriptor identities only. Never collect paths, arguments or other processes."""
    if type(pid) is not int or pid <= 0:
        raise ValueError("Expected a live IQ1 reader.")
    result = subprocess.run(
        [
            "/usr/sbin/lsof",
            "-nP",
            "-a",
            "-p",
            str(pid),
            "-F0pDift",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        check=True,
        timeout=5,
    )
    header, *lines = result.stdout.splitlines()
    if header != f"p{pid}".encode() + b"\0":
        raise ValueError("Unexpected IQ1 reader identity.")
    mappings, descriptors = set(), set()
    for line in lines:
        fields = {item[:1]: item[1:] for item in line.split(b"\0") if item}
        if fields.get(b"t") == b"REG":
            if b"D" in fields and b"i" in fields:
                identity = (int(fields[b"D"], 16), int(fields[b"i"]))
                fd = fields.get(b"f", b"")
                if fd == b"txt":
                    mappings.add(identity)
                elif fd.isdigit():
                    descriptors.add(identity)
    return mappings, descriptors
