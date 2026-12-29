"""Check first-edit routing and streamed results from a signed Mac installer."""

import argparse
import hashlib
import json
import plistlib
import tempfile
from pathlib import Path

from desktop_download import digest
from file_edit_cases import file_cases
from measure_release_site import mounted, serving, utc
from release_surfaces import check_lts_edit

from evoninfer import config, hardware
from evoninfer.engine import lts


def check_case(connection, name, inputs, expected):
    """Require exact output and a matching owner trace for one file task."""
    body = dict(
        inputs,
        model=config.MODEL,
        user=f"check-{name}",
        stream=True,
        temperature=0,
        reasoning_effort="off",
        max_tokens=112,
        stream_options={"include_usage": True},
    )
    text = ""
    tokens = None
    done = False
    with connection.open(
        "/v1/chat/completions",
        "POST",
        body,
        timeout=150,
        target_only=name == "read-rate",
    ) as response:
        request_id = response.headers["X-Request-ID"]
        for line in response:
            if line.strip() == b"data: [DONE]":
                done = True
                break
            if not line.startswith(b"data: "):
                continue
            frame = json.loads(line[6:])
            if "error" in frame:
                raise ValueError(f"{name}: stream failed")
            if frame.get("choices"):
                text += frame["choices"][0]["delta"].get("content") or ""
            if frame.get("usage"):
                tokens = frame["usage"]["completion_tokens"]
    if not done or not tokens or text.strip() != expected:
        raise ValueError(f"{name}: incomplete or incorrect streamed answer")
    row = connection.request(f"/evoninfer/traces/{request_id}")
    if not (
        row["status"] == 200
        and row["output_tokens"] == tokens
        and row.get("id") == request_id
        and row.get("provenance_status") == "verified"
        and row.get("sources_truncated") is False
        and row.get("finish") == "stop"
    ):
        raise ValueError(f"{name}: unexpected route or trace")
    sources = row["engine_sources"]
    case = dict(
        task=name,
        exact_answer=True,
        answer_sha256=hashlib.sha256(text.strip().encode()).hexdigest(),
        output_tokens=tokens,
        engine_request_id=row["engine_request_id"],
        decode_mode=row["decode_mode"],
        sources=sources,
        speculative_accepted=sources.count("D"),
        engine_accepted=row["native"]["speculative_accepted"],
        proposed=row["native"]["speculative_proposed"],
        lookup_status=row["lookup_status"],
        expert_routing_status=row["expert_routing_status"],
    )
    check_lts_edit(case, expected)
    return case


def check(image, target):
    """Run the two automatic MTP edits and one target-only read with the LTS."""
    options = (
        "--context",
        "16384",
        "--slots",
        "1",
        "--max-tokens",
        "224",
        "--effort",
        "off",
        "--total-mib",
        "12288",
        "--gguf-release",
        lts.WEIGHTS,
    )
    with (
        tempfile.TemporaryDirectory() as volume,
        tempfile.TemporaryDirectory() as home,
        mounted(image, Path(volume)) as engine,
        serving(engine, target, Path(home), options) as connection,
    ):
        info = plistlib.loads((engine.parents[1] / "Info.plist").read_bytes())
        connection.request("/evoninfer/tracing", "PUT", {"enabled": True})
        cases = [check_case(connection, *case) for case in file_cases()]
        return dict(
            protocol="signed-first-edit-lts-v1",
            engine_tag=lts.TAG,
            tag="v" + info["CFBundleShortVersionString"],
            source=info["EvonSourceCommit"],
            build=info["CFBundleVersion"],
            image_sha256=digest(image),
            checked_at=utc(),
            host=hardware.identity(),
            model=config.MODEL,
            options=options,
            cases=cases,
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("image", "target", "output"):
        parser.add_argument("--" + arg, required=True, type=Path)
    args = parser.parse_args()
    record = check(args.image.resolve(), args.target.resolve())
    args.output.write_text(json.dumps(record, indent=2) + "\n")
    print("Verified signed first-edit routing and exact streamed output.")
