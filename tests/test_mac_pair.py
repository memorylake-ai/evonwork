"""Exercise the local release gate without connecting to any machine."""

import json
import subprocess
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import mac_pair as pair  # noqa: E402

RECORD = dict(sha256="a" * 64, source="b" * 40, tag="v0.11.2")
M1_PRO = "Apple M1 Pro\t17179869184\tMacBookPro18,3\t26.6\t25G83"
M2 = "Apple M2 Max\t103079215104\tMac14,5\t26.6\t25G83"


def test_untrusted_host_key_never_gets_a_login(monkeypatch, tmp_path):
    pin = tmp_path / "known_hosts"
    pin.write_text("old pin")
    monkeypatch.setattr(pair, "PIN", pin)
    outputs = iter([b"mac.local ssh-ed25519 test", b"256 SHA256:unknown"])
    monkeypatch.setattr(
        subprocess, "check_output", lambda *a, **kw: next(outputs)
    )
    with pytest.raises(ValueError, match="fingerprint"):
        pair.pair("evonci@mac.local", "SHA256:trusted")
    assert pin.read_text() == "old pin"


def test_pair_uses_lan_ipv4_and_keeps_hostname(monkeypatch, tmp_path):
    pin = tmp_path / "known_hosts"
    monkeypatch.setattr(pair, "PIN", pin)
    key = b"mac.local ssh-ed25519 fixture\n"

    def run(cmd, **kwargs):
        if cmd[0].endswith("ssh-keyscan"):
            assert "-4" in cmd and cmd[-1] == "mac.local"
            return b"# mac.local:22 SSH-2.0-OpenSSH_10.6\n" + key
        if cmd[0].endswith("ssh-keygen"):
            assert kwargs["input"] == key
            return b"256 SHA256:expected"
        assert "-4" in cmd and cmd[-2:] == ["evonci@mac.local", "inventory"]
        assert not pin.exists()
        return M1_PRO

    monkeypatch.setattr(subprocess, "check_output", run)
    assert (
        pair.pair("evonci@mac.local", "SHA256:expected")["chip"]
        == "Apple M1 Pro"
    )
    assert pin.read_bytes() == key


@pytest.mark.parametrize("address", ["-i", "root@mac", "mac;ls", "one two"])
def test_address_is_not_a_command(address):
    with pytest.raises(ValueError):
        pair.hostname(address)


@pytest.mark.parametrize(
    "result",
    [
        M2,
        M1_PRO.replace("Apple M1 Pro", "Apple M1"),
        M1_PRO.replace("Apple M1 Pro", "Apple M1 Max"),
        M1_PRO.replace("MacBookPro", "VirtualMac"),
        M1_PRO.replace("17179869184", "34359738368"),
    ],
)
def test_real_m1_pro_required(result):
    with pytest.raises(ValueError):
        pair.parse("m1-pro-16", [result], [])


@pytest.mark.parametrize(
    "command", ["whoami", "check fake", "inventory && echo bad"]
)
def test_forced_command_refuses_general_shell(command):
    run = subprocess.run(
        ["/bin/sh", pair.PROBE],
        env={"SSH_ORIGINAL_COMMAND": command},
        capture_output=True,
    )
    assert run.returncode and not run.stdout


@pytest.mark.parametrize("failure", [None, "truncated", "offline"])
def test_both_macs_required_and_attempts_preserved(
    monkeypatch, tmp_path, failure
):
    pin = tmp_path / "known_hosts"
    pin.write_text("test.local ssh-ed25519 test")
    monkeypatch.setattr(pair, "PIN", pin)
    monkeypatch.setattr(pair, "LOG", tmp_path / "log")
    image = tmp_path / "client.dmg"
    image.write_bytes(b"fixture")

    def run(cmd, *, stdin, **kwargs):
        remote = cmd[0].endswith("/ssh")
        assert stdin.read() == b"fixture"
        if remote:
            assert "-4" in cmd
            assert "-oStrictHostKeyChecking=yes" in cmd
            assert cmd[-2] == "evonci@test.local"
            assert cmd[-1] == "check " + " ".join(RECORD.values())
        checks = (
            pair.CHECKS[:-1]
            if remote and failure == "truncated"
            else pair.CHECKS
        )
        return subprocess.CompletedProcess(
            cmd,
            255 if remote and failure == "offline" else 0,
            "\n".join([M1_PRO if remote else M2, *checks]),
        )

    monkeypatch.setattr(subprocess, "run", run)
    if failure:
        with pytest.raises((ValueError, subprocess.CalledProcessError)):
            pair.verify(RECORD, image)
    else:
        results = pair.verify(RECORD, image)
        assert "test.local" not in json.dumps(results)
        for invalid in (
            results[:1],
            results[::-1],
            [results[0], dict(results[1], installer_sha256="0" * 64)],
        ):
            with pytest.raises(ValueError):
                pair.validate(RECORD, invalid)
    attempts = [json.loads(row) for row in pair.LOG.read_text().splitlines()]
    assert [row["passed"] for row in attempts] == [True, failure is None]


def test_recorded_macs_match_release():
    tag = "v0.11.1"
    release = pair.ROOT / f"website/public/releases/{tag}.json"
    evidence = pair.ROOT / f"project/acceptance/{tag}-physical-macs.json"
    record = json.loads(release.read_text())
    reports = json.loads(evidence.read_text())["mac_clients"]
    assert record["tag"] == tag
    pair.validate(record, reports)
