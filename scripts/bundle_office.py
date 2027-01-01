"""Stage the pinned Office libraries for Work's existing offline CPython."""

import json
import re
import shutil
import stat
import subprocess
import tempfile
from pathlib import Path
from zipfile import ZipFile

from desktop_download import verified_download

LOCK = Path(__file__).with_name("office-wheels.json")


def extract_library(archive, site):
    """Install library files and notices only, without installers or scripts."""
    with ZipFile(archive) as wheel:
        for item in wheel.infolist():
            name = item.filename
            path = Path(name)
            if (
                not path.parts
                or path.is_absolute()
                or ".." in path.parts
                or "\\" in name
                or stat.S_ISLNK(item.external_attr >> 16)
                or path.suffix.lower() == ".pth"
            ):
                raise ValueError(f"Unsafe Office wheel member: {name}")
            if item.is_dir() or path.parts[0].endswith(".data"):
                continue
            dest = site / path
            dest.parent.mkdir(exist_ok=True, parents=True)
            with wheel.open(item) as src, dest.open("xb") as dst:
                shutil.copyfileobj(src, dst)


def install_office(runtime, site, work):
    """Require all Office modules to load from the staged runtime before signing."""
    for pin in json.loads(LOCK.read_bytes()):
        path = pin["path"]
        if not re.fullmatch(
            r"[a-f0-9]{2}/[a-f0-9]{2}/[a-f0-9]{60}/[\w.-]+\.whl", path
        ):
            raise ValueError("Invalid Office wheel pin")
        archive = verified_download(
            work,
            Path(path).name,
            "https://files.pythonhosted.org/packages/" + path,
            pin["sha256"],
        )
        extract_library(archive, site)
    verify_office(runtime)


OFFICE_CHECK = """
from pathlib import Path
import docx, openpyxl, pptx, xlsxwriter, PIL.Image, lxml.etree

doc = docx.Document()
doc.add_paragraph("季度复盘")
doc.save("report.docx")
assert docx.Document("report.docx").paragraphs[0].text == "季度复盘"
book = openpyxl.Workbook()
book.active["A1"] = 1120
book.save("sales.xlsx")
assert openpyxl.load_workbook("sales.xlsx").active["A1"].value == 1120
deck = pptx.Presentation()
deck.slides.add_slide(deck.slide_layouts[0]).shapes.title.text = "销售汇总"
deck.save("brief.pptx")
assert pptx.Presentation("brief.pptx").slides[0].shapes.title.text == "销售汇总"
assert {p.name for p in Path.cwd().iterdir()} == {"brief.pptx", "sales.xlsx", "report.docx"}
"""


def verify_office(runtime):
    """Require offline file round trips in an empty home, including after signing."""
    with tempfile.TemporaryDirectory() as home:
        subprocess.run(
            [
                "/usr/bin/sandbox-exec",
                "-p",
                "(version 1)(allow default)(deny network*)",
                runtime.resolve() / "bin/python3",
                "-I",
                "-B",
                "-c",
                OFFICE_CHECK,
            ],
            cwd=home,
            env={"HOME": home, "PATH": "/usr/bin:/bin"},
            timeout=60,
            check=True,
        )
