"""Start the LTS engine with a fresh configuration, once per local store."""

import fcntl
import json
import os
from contextlib import ExitStack
from urllib.parse import urlsplit

from evoninfer import config, model_files, profiles, setup_runtime
from evoninfer.engine import lts

# This is a configuration generation, independent of the LTS patch or app build.
BASELINE = "evonwork_engine_v1"
OBSOLETE = (
    profiles.KEY,
    "setup_last_ready",
    "setup_live_binding",
    "setup_job",
    "server_start",
    "engine_preferences",
    "background_enabled",
    "local_bot_limits",
)


def library_hint(state):
    """Reuse an existing IQ1 location without treating files as verified."""
    for row in (
        state.get("setup_last_ready"),
        state.get("setup_job"),
        *(state.get(profiles.KEY) or {}).get("items", []),
    ):
        choice = (row or {}).get("choice") or {}
        if choice.get("weight_release") != lts.WEIGHTS:
            continue
        try:
            path = model_files.directory(choice.get("library", ""))
            if path is None:
                return ""
            root = path / "evoninfer-models" / "evon-weights"
            if not root.is_symlink() and any(
                (root / name).is_dir() and not (root / name).is_symlink()
                for name in (
                    lts.WEIGHTS,
                    f".{lts.WEIGHTS}.download",
                    f".{lts.WEIGHTS}.delta",
                )
            ):
                return str(path)
        except (OSError, ValueError, RuntimeError):
            continue
    return ""


def initialize(store):
    """Retire old launch records atomically before a console can wake the queue."""
    if store.setting(BASELINE, None) is not None:
        return
    runtime = setup_runtime.installation()
    if runtime.get("engine_provider") != "evonmaxinfer" or not runtime.get(
        "gguf_available"
    ):
        return
    with ExitStack() as locks:
        for path in (
            config.state_dir() / "setup.lock",
            store.path.with_suffix(".downloads.lock"),
        ):
            handle = locks.enter_context(
                os.fdopen(
                    os.open(
                        path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600
                    ),
                    "r+b",
                )
            )
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return
        with store.connection() as db:
            db.execute("BEGIN IMMEDIATE")
            if db.execute(
                "SELECT 1 FROM settings WHERE key=?", (BASELINE,)
            ).fetchone():
                return
            state = {}
            for key in (profiles.KEY, "setup_last_ready", "setup_job"):
                row = db.execute(
                    "SELECT value FROM settings WHERE key=?", (key,)
                ).fetchone()
                if row:
                    state[key] = json.loads(row[0])
            hint = library_hint(state)
            db.executemany(
                "DELETE FROM settings WHERE key=?", [(k,) for k in OBSOLETE]
            )
            endpoint = db.execute(
                "SELECT value FROM settings WHERE key='local_endpoint'"
            ).fetchone()
            if endpoint and (port := urlsplit(json.loads(endpoint[0])).port):
                db.execute(
                    "INSERT INTO settings VALUES (?,?)",
                    (
                        "engine_preferences",
                        json.dumps(dict(revision=0, profile=dict(port=port))),
                    ),
                )
            db.execute(
                "INSERT INTO settings VALUES (?,?)",
                (BASELINE, json.dumps(dict(library=hint))),
            )
