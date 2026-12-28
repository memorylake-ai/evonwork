"""Owner-operated checks on two physical Macs. No runner or model required."""

import argparse
import json
import re
import subprocess
import tempfile
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROBE = ROOT / "scripts/mac_client_check.sh"
KEY = Path.home() / ".ssh/evonwork_m1_ci"
PIN = KEY.with_suffix(".known_hosts")
LOG = ROOT / ".build/mac-pair/attempts.jsonl"
HOSTS = {
    "m2-max-96": ("Apple M2 Max", 96 * 2**30),
    "m1-pro-16": ("Apple M1 Pro", 16 * 2**30),
}
CHECKS = [
    "sha256",
    "disk-image",
    "signed-app",
    "identity",
    "client-host",
    "work-cli",
]


def hostname(value):
    """Accept one DNS name or IPv4 address, never SSH options or shell input."""
    value = value.removeprefix("evonci@")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.-]{0,252}", value):
        raise ValueError("Expected the M1 Pro hostname or IPv4 address")
    return value


def command(role, args, pin):
    """Use only the paired user, key and host key, regardless of SSH config."""
    if role == "m2-max-96":
        return ["/bin/sh", str(PROBE), role, *args]
    if not pin.is_file():
        raise ValueError("Pair the M1 Pro with scripts/mac_pair.py pair first")
    host = hostname(pin.read_text().split()[0])
    script = " ".join(["check", *args]) if args else "inventory"
    return [
        "/usr/bin/ssh",
        "-4",  # Match the LAN IPv4 restriction in authorized_keys.
        "-F",
        "/dev/null",
        "-T",
        "-i",
        str(KEY),
        "-oBatchMode=yes",
        "-oIdentitiesOnly=yes",
        "-oForwardAgent=no",
        "-oClearAllForwardings=yes",
        "-oConnectTimeout=8",
        "-oStrictHostKeyChecking=yes",
        "-oHostKeyAlgorithms=ssh-ed25519",
        "-oGlobalKnownHostsFile=/dev/null",
        f"-oUserKnownHostsFile={pin}",
        f"evonci@{host}",
        script,
    ]


def parse(role, lines, checks):
    """Allow only public system information and completed check names."""
    if not lines or lines[1:] != checks:
        raise ValueError(f"Incomplete checks on {role}")
    chip, ram, model, os_version, build = lines[0].split("\t")
    if (
        (chip, int(ram)) != HOSTS[role]
        or not re.fullmatch(r"Mac[a-zA-Z]*[0-9]+,[0-9]+", model)
        or not re.fullmatch(r"[0-9]+(?:\.[0-9]+){1,2}", os_version)
        or not re.fullmatch(r"[0-9]+[A-Z][0-9]+[a-z]?", build)
    ):
        raise ValueError(f"Unexpected hardware or OS for {role}")
    return dict(
        role=role,
        chip=chip,
        ram_bytes=int(ram),
        model=model,
        macos=os_version,
        build=build,
        checks=checks,
    )


def inventory(role, pin=PIN):
    """Probe the OS and physical hardware without staging or launching a client."""
    data = subprocess.check_output(
        command(role, [], pin), stdin=subprocess.DEVNULL, text=True, timeout=25
    )
    return parse(role, data.splitlines(), [])


def pair(address, fingerprint):
    """Verify a fingerprint shown on the M1 Pro before allowing the first login."""
    host = hostname(address)
    key = subprocess.check_output(
        ["/usr/bin/ssh-keyscan", "-4", "-T", "5", "-t", "ed25519", host],
        timeout=15,
    )
    # Some OpenSSH builds include the server banner on stdout.
    rows = [
        line for line in key.splitlines() if line and not line.startswith(b"#")
    ]
    if len(rows) != 1 or not rows[0].startswith(
        host.encode() + b" ssh-ed25519 "
    ):
        raise ValueError("Expected one Ed25519 host key")
    key = rows[0] + b"\n"
    observed = (
        subprocess.check_output(["/usr/bin/ssh-keygen", "-lf", "-"], input=key)
        .decode()
        .split()[1]
    )
    if fingerprint != observed or not fingerprint.startswith("SHA256:"):
        raise ValueError(
            "M1 Pro host fingerprint mismatch. No login attempted."
        )
    with tempfile.TemporaryDirectory(dir=PIN.parent) as tmp:
        candidate = Path(tmp) / "known_hosts"
        candidate.write_bytes(key)
        candidate.chmod(0o600)
        result = inventory("m1-pro-16", candidate)
        candidate.replace(PIN)
    return result


def check_client(record, image, role):
    """Run one signed client check, retaining partial results on failure."""
    args = [record["sha256"], record["source"], record["tag"]]
    LOG.parent.mkdir(parents=True, exist_ok=True)
    attempt = dict(
        role=role,
        installer_sha256=args[0],
        source=args[1],
        tag=args[2],
        started_utc=datetime.now(timezone.utc).isoformat(),
        passed=False,
    )
    try:
        with image.open("rb") as stream:
            run = subprocess.run(
                command(role, args, PIN),
                stdin=stream,
                stdout=subprocess.PIPE,
                text=True,
                timeout=900,
                check=False,
            )
        lines = run.stdout.splitlines()
        attempt["exit_code"] = run.returncode
        attempt["completed"] = [x for x in lines[1:] if x in CHECKS]
        run.check_returncode()
        attempt.update(parse(role, lines, CHECKS), passed=True)
    finally:
        attempt["finished_utc"] = datetime.now(timezone.utc).isoformat()
        with LOG.open("a", encoding="utf8") as log:
            log.write(json.dumps(attempt) + "\n")
    return attempt


def validate(record, results):
    """Bind both physical client checks to the qualified release on replay."""
    if not isinstance(results, list) or len(results) != len(HOSTS):
        raise ValueError("Both physical Mac checks are required")
    for role, row in zip(HOSTS, results, strict=True):
        if (
            row["role"] != role
            or row["passed"] is not True
            or row["exit_code"] != 0
            or row["installer_sha256"] != record["sha256"]
            or row["source"] != record["source"]
            or row["tag"] != record["tag"]
            or row["checks"] != CHECKS
            or row["completed"] != CHECKS
            or datetime.fromisoformat(row["started_utc"])
            > datetime.fromisoformat(row["finished_utc"])
        ):
            raise ValueError(f"Incorrect client evidence for {role}")
        fields = ("chip", "ram_bytes", "model", "macos", "build")
        parse(role, ["\t".join(str(row[k]) for k in fields)], [])
    return results


def verify(record, image):
    """Require a fresh pass from each host on the same installer."""
    return validate(
        record, [check_client(record, image, role) for role in HOSTS]
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    pairing = commands.add_parser("pair")
    pairing.add_argument("address")
    pairing.add_argument("fingerprint")
    probe = commands.add_parser("inventory")
    probe.add_argument("roles", nargs="*", default=list(HOSTS))
    options = parser.parse_args()
    if options.operation == "pair":
        print(json.dumps(pair(options.address, options.fingerprint), indent=2))
    else:
        for machine in options.roles:
            if machine not in HOSTS:
                parser.error(f"Unknown Mac {machine}")
            print(json.dumps(inventory(machine), indent=2))
