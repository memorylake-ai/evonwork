"""A local promotion must re-verify the downloaded asset and fail closed."""

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import local_mac_verify as mac  # noqa: E402
import publish_mac_site as publisher  # noqa: E402


@pytest.mark.parametrize("local,run", [(True, 1), (False, None)])
def test_require_one_method(local, run):
    with pytest.raises(ValueError, match="exactly one"):
        publisher.verify_distribution({}, "owner/repo", run, local, False)


def test_wrong_download_never_reaches_mount(monkeypatch):
    monkeypatch.setattr(mac.sys, "platform", "darwin")
    monkeypatch.setattr(mac.platform, "machine", lambda: "arm64")
    monkeypatch.setattr(mac, "client_synced", lambda *_: None)

    def download(cmd, **kwargs):
        assert cmd[:3] == ["gh", "release", "download"]
        (cmd[-1] / "fixture.dmg").write_bytes(b"wrong image")

    monkeypatch.setattr(mac.subprocess, "run", download)
    record = dict(
        tag="v0.11.1", source="a" * 40, image="fixture.dmg", sha256="0" * 64
    )
    with pytest.raises(ValueError, match="differs"):
        publisher.verify_distribution(record, "owner/repo", None, True, False)


def test_local_provenance_has_no_hosted_run(monkeypatch):
    def unexpected(*_):
        pytest.fail("Local verification must not contact GitHub Actions")

    monkeypatch.setattr(publisher, "gh_api", unexpected)
    proof = {"method": "local-macos-arm64-v1"}
    monkeypatch.setattr(mac, "verify", lambda *_: proof)
    assert publisher.verify_distribution(
        {}, "owner/repo", None, True, False
    ) == {"verification": proof}
