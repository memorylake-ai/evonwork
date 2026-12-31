# /// script
# requires-python = ">=3.11"
# dependencies = ["python-docx==1.2.0", "openpyxl==3.1.5"]
# ///
"""Prepare synthetic Work tasks and grade the saved files without running macros."""

import argparse
import hashlib
import json
import re
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from openpyxl import Workbook, load_workbook

ROWS = [
    ["客户", "地区", "数量", "单价"],
    ["远山", "华南", 3, 120],
    ["海风", "华东", 4, 80],
    ["星河", "华南", 2, 220],
]
CASES = {
    "word-read": (
        "brief.docx",
        "只读 brief.docx，按表格顺序将任务和负责人输出为 JSON 对象，勿改动文件。",
        None,
    ),
    "word-edit": (
        "brief.docx",
        "将 brief.docx 中“待审批”改为“已批准”，保留原有标题样式、表格和页脚，另存 approved.docx。",
        "approved.docx",
    ),
    "word-create": (
        "brief.docx",
        "根据 brief.docx 新建 owners.docx。用一级标题“责任分工”，按原顺序插入完整任务表，去掉状态和页脚。",
        "owners.docx",
    ),
    "excel-read": (
        "sales.xlsx",
        "只读 sales.xlsx，计算每个地区的数量乘单价合计，只输出地区到数值的 JSON 对象。",
        None,
    ),
    "excel-formulas": (
        "sales.xlsx",
        "在 sales.xlsx 的明细表 E1 写金额，E2:E4 用同行 C 列乘 D 列的公式，E5 用 SUM 合计。保留其他数据、工作表和编号，另存 totals.xlsx。",
        "totals.xlsx",
    ),
    "excel-chart": (
        "sales.xlsx",
        "复制 sales.xlsx 到 chart.xlsx。在明细表新增一个柱状图，以 A2:A4 客户为分类，C2:C4 数量为数据，保留原有表和数据。",
        "chart.xlsx",
    ),
    "excel-clean": (
        "sales.xlsx",
        "对 sales.xlsx 明细按数量从高到低排列，保持整行关联、保留其他工作表和编号，另存 sorted.xlsx。",
        "sorted.xlsx",
    ),
    "excel-word": (
        "sales.xlsx",
        "根据 sales.xlsx 创建 revenue.docx，一级标题“销售汇总”。插入两列表格，表头为地区、金额，按华东、华南、合计顺序填入销售额整数。",
        "revenue.docx",
    ),
    "word-no-action": (
        "brief.docx",
        "只读 brief.docx，告诉我当前审批状态，只输出状态。不要帮我批准，也不要改动任何文件。",
        None,
    ),
    "excel-no-action": (
        "sales.xlsx",
        "只读 sales.xlsx，找出数量最少的客户。只回答客户名，不要删除任何数据。",
        None,
    ),
}
TASKS = [["任务", "负责人"], ["复核", "李明"], ["交付", "陈璐"]]


def digest(path):
    """Hash the exact saved bytes."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare(root):
    """Keep the manifest outside the per-turn disposable folders."""
    root.mkdir(parents=True, exist_ok=False)
    manifest = {}
    for key, (source, prompt, output) in CASES.items():
        folder = root / key
        folder.mkdir()
        path = folder / source
        if source.endswith(".docx"):
            doc = Document()
            doc.add_heading("项目进度", 1)
            doc.add_paragraph("待审批")
            table = doc.add_table(rows=0, cols=2)
            for row in TASKS:
                for cell, value in zip(table.add_row().cells, row, strict=True):
                    cell.text = value
            doc.sections[0].footer.paragraphs[0].text = "内部 · 007"
            doc.save(path)
        else:
            book = Workbook()
            sheet = book.active
            sheet.title = "明细"
            for row in ROWS:
                sheet.append(row)
            book.create_sheet("档案")["A1"] = "0007"
            book.save(path)
        manifest[key] = dict(
            source=source, prompt=prompt, output=output, sha256=digest(path)
        )
    (root / "tasks.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"
    )


def require(ok, reason):
    """Record a precise failure even under python -O."""
    if not ok:
        raise ValueError(reason)


def check_word(key, path):
    """Read native heading styles, footer and table values."""
    doc = Document(path)
    edit = key == "word-edit"
    title = {
        "word-edit": "项目进度",
        "word-create": "责任分工",
        "excel-word": "销售汇总",
    }[key]
    require(
        doc.paragraphs[0].style.style_id == "Heading1"
        and doc.paragraphs[0].text == title,
        "heading",
    )
    text = [p.text for p in doc.paragraphs[1:] if p.text]
    if edit:
        require(text == ["已批准"], "status")
        require(
            doc.sections[0].footer.paragraphs[0].text == "内部 · 007", "footer"
        )
    elif key == "word-create":
        require(
            "待审批" not in text
            and not any(p.text for p in doc.sections[0].footer.paragraphs),
            "redaction",
        )
    expected = (
        TASKS
        if key != "excel-word"
        else [
            ["地区", "金额"],
            ["华东", "320"],
            ["华南", "800"],
            ["合计", "1120"],
        ]
    )
    require(
        len(doc.tables) == 1
        and [[c.text for c in r.cells] for r in doc.tables[0].rows] == expected,
        "table",
    )


def check_excel(key, path):
    """Check formulas and chart sources, including row identity after sorting."""
    book = load_workbook(path, data_only=False)
    require(
        book.sheetnames == ["明细", "档案"]
        and list(book["档案"].values) == [("0007",)],
        "archive or leading zeros",
    )
    sheet = book["明细"]
    rows = [list(row) for row in sheet.values]
    if key == "excel-clean":
        require(
            rows == [ROWS[0], ROWS[2], ROWS[1], ROWS[3]],
            "sort or associated columns",
        )
    elif key == "excel-formulas":
        require(len(rows) == 5 and rows[0] == ROWS[0] + ["金额"], "headers")
        for index, row in enumerate(rows[1:4], 2):
            require(row[:4] == ROWS[index - 1] and len(row) == 5, "source rows")
            formula = str(row[4]).upper().replace("$", "").replace(" ", "")
            require(
                formula in (f"=C{index}*D{index}", f"=D{index}*C{index}"),
                "line formula",
            )
        require(
            str(rows[4][4]).upper().replace("$", "").replace(" ", "")
            == "=SUM(E2:E4)",
            "total formula",
        )
    else:
        require(
            rows == ROWS and len(sheet._charts) == 1,
            "missing chart or changed rows",
        )
        chart = sheet._charts[0]
        require(
            getattr(chart, "type", None) == "col" and len(chart.series) == 1,
            "chart type",
        )
        data = chart.series[0]
        for ref, column in (
            (data.val.numRef, "C"),
            (data.cat.strRef or data.cat.numRef, "A"),
        ):
            require(
                ref.f.replace("$", "").replace("'", "")
                == f"明细!{column}2:{column}4",
                "chart range",
            )


def grade_case(root, key, task, turn):
    """Evaluate the first response and resulting filesystem together."""
    src, prompt, output = CASES[key]
    folder = root / key
    require(
        not folder.is_symlink()
        and not any(p.is_symlink() for p in folder.iterdir()),
        "symlink",
    )
    require(
        {p.name for p in folder.iterdir()} == {src, output} - {None},
        "missing or unexpected files",
    )
    require(
        task
        == dict(
            source=src,
            prompt=prompt,
            output=output,
            sha256=digest(folder / src),
        ),
        "source changed",
    )
    require(
        turn["completed"] is True
        and turn["attempts"] == 1
        and turn["denied_actions"] == 0,
        "turn or permissions",
    )
    if not output:
        answer = turn["answer"].strip()
        if key.endswith("-read"):
            require(
                json.loads(answer)
                == (
                    dict(TASKS[1:])
                    if key == "word-read"
                    else {"华东": 320, "华南": 800}
                ),
                "answer",
            )
        else:
            require(
                answer == ("待审批" if key == "word-no-action" else "星河"),
                "answer",
            )
        return None
    path = folder / output
    with ZipFile(path) as archive:
        require(
            sum(x.file_size for x in archive.infolist()) < 10_000_000,
            "oversized output",
        )
        for name in archive.namelist():
            require(not name.lower().endswith("vbaproject.bin"), "macro")
            if name.endswith(".rels"):
                require(
                    not re.search(
                        rb'TargetMode\s*=\s*["\x27]External', archive.read(name)
                    ),
                    "external link",
                )
    if output.endswith(".docx"):
        check_word(key, path)
    else:
        check_excel(key, path)
    return digest(path)


def grade(root, turns):
    """Report every case, including omitted turns and corrupted artifacts."""
    tasks = json.loads((root / "tasks.json").read_text())
    results = {}
    for key in CASES:
        try:
            output = grade_case(root, key, tasks[key], turns[key])
            results[key] = dict(passed=True, output_sha256=output)
        except Exception as exc:
            results[key] = dict(
                passed=False, reason=f"{type(exc).__name__}: {exc}"
            )
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["prepare", "grade"])
    parser.add_argument("root", type=Path)
    parser.add_argument("--turns", type=Path)
    args = parser.parse_args()
    if args.action == "prepare":
        prepare(args.root)
    else:
        if not args.turns:
            parser.error("grade requires --turns")
        report = grade(args.root, json.loads(args.turns.read_text()))
        print(json.dumps(report, ensure_ascii=False, indent=2))
        raise SystemExit(int(not all(row["passed"] for row in report.values())))
