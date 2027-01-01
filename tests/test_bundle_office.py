"""Check Work Office library staging without downloading third-party code."""

import stat
from pathlib import Path
from zipfile import ZipFile, ZipInfo

import pytest


@pytest.fixture
def bundle_office(monkeypatch):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    import bundle_office

    return bundle_office


def test_office_inputs_are_complete(bundle_office, monkeypatch, tmp_path):
    inputs = []
    imports = []
    wheel = tmp_path / "empty.whl"
    with ZipFile(wheel, "w"):
        pass

    def download(work, name, url, sha):
        assert work == tmp_path
        assert url.startswith("https://files.pythonhosted.org/packages/")
        assert url.endswith("/" + name)
        assert len(bytes.fromhex(sha)) == 32
        inputs.append(name.split("-")[0])
        return wheel

    monkeypatch.setattr(bundle_office, "verified_download", download)
    monkeypatch.setattr(
        bundle_office.subprocess,
        "run",
        lambda cmd, **kw: imports.append(cmd) if kw["check"] else None,
    )
    bundle_office.install_office(tmp_path, tmp_path, tmp_path)
    assert sorted(inputs) == sorted(
        [
            "et_xmlfile",
            "lxml",
            "openpyxl",
            "pillow",
            "python_docx",
            "python_pptx",
            "typing_extensions",
            "xlsxwriter",
        ]
    )
    assert imports[0][3:7] == [
        tmp_path.resolve() / "bin/python3",
        "-I",
        "-B",
        "-c",
    ]


def test_extract_library_preserves_notices_and_refuses_collisions(
    bundle_office, tmp_path
):
    wheel = tmp_path / "office.whl"
    with ZipFile(wheel, "w") as z:
        z.writestr("office/library.py", "example")
        z.writestr("office.dist-info/licenses/LICENSE", "text")
        z.writestr("office.data/scripts/extract.py", "script")
    bundle_office.extract_library(wheel, tmp_path)
    assert (tmp_path / "office/library.py").read_text() == "example"
    assert (
        tmp_path / "office.dist-info/licenses/LICENSE"
    ).read_text() == "text"
    assert not (tmp_path / "office.data").exists()
    with pytest.raises(FileExistsError):
        bundle_office.extract_library(wheel, tmp_path)


@pytest.mark.parametrize(
    "name", ["../outside", "/absolute", "bad.pth", "link", "bad\\path"]
)
def test_reject_unsafe_wheel_member(bundle_office, tmp_path, name):
    wheel = tmp_path / "office.whl"
    info = ZipInfo(name)
    if name == "link":
        info.external_attr = (stat.S_IFLNK | 0o777) << 16
    with ZipFile(wheel, "w") as z:
        z.writestr(info, "dummy")
    with pytest.raises(ValueError, match="Unsafe Office"):
        bundle_office.extract_library(wheel, tmp_path)
