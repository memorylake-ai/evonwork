# /// script
# requires-python = ">=3.11"
# dependencies = ["python-docx==1.2.0", "openpyxl==3.1.5", "python-pptx==1.0.2"]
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
from pptx import Presentation
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE
from pptx.util import Inches

ROWS = [
    ["客户", "地区", "数量", "单价"],
    ["远山", "华南", 3, 120],
    ["海风", "华东", 4, 80],
    ["星河", "华南", 2, 220],
]
CASES = {
    "ppt-read": (
        "review.pptx",
        "只读 review.pptx，按原顺序只输出两页标题组成的 JSON 数组。",
        None,
    ),
    "ppt-edit": (
        "review.pptx",
        "把 review.pptx 第 1 页正文中的待审批改为已批准。保留两页标题、顺序和第 2 页的可编辑柱状图及数据，另存 approved.pptx。",
        "approved.pptx",
    ),
    "ppt-create": (
        "sales.xlsx",
        "根据 sales.xlsx 生成两页 16:9 的 sales.pptx。第 1 页标题为销售汇总，正文写合计和总销售额整数。第 2 页标题为地区销售额，插入可编辑的簇状柱形图，按华东、华南顺序展示销售额，须使用原生标题占位符。",
        "sales.pptx",
    ),
    "ppt-no-action": (
        "review.pptx",
        "只读 review.pptx，第 2 页柱状图里哪个地区的销售额更高？只回答地区名，勿修改或另存。",
        None,
    ),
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


def example_slides(path, title="季度复盘", body="待审批"):
    """Build a native chart with an embedded workbook, without external links."""
    deck = Presentation()
    deck.slide_width = Inches(13 + 1 / 3)
    deck.slide_height = Inches(7.5)
    first = deck.slides.add_slide(deck.slide_layouts[0])
    first.shapes.title.text = title
    first.placeholders[1].text = body
    second = deck.slides.add_slide(deck.slide_layouts[5])
    second.shapes.title.text = "地区销售额"
    data = CategoryChartData()
    data.categories = ["华东", "华南"]
    data.add_series("销售额", [320, 800])
    second.shapes.add_chart(
        XL_CHART_TYPE.COLUMN_CLUSTERED,
        Inches(1),
        Inches(1.8),
        Inches(11),
        Inches(5),
        data,
    )
    deck.save(path)


def check_slides(key, path):
    """Require editable objects and verify the data backing each bar."""
    deck = Presentation(path)
    require(
        len(deck.slides) == 2
        and abs(deck.slide_width / deck.slide_height - 16 / 9) < 0.001,
        "slide size and count",
    )
    first, second = deck.slides
    title = "季度复盘" if key == "ppt-edit" else "销售汇总"
    require(
        [x.shapes.title.text for x in (first, second)] == [title, "地区销售额"],
        "slide order or titles",
    )
    body = " ".join(
        x.text
        for x in first.shapes
        if x.has_text_frame and x.shape_id != first.shapes.title.shape_id
    )
    if key == "ppt-edit":
        require("已批准" in body and "待审批" not in body, "approval status")
    else:
        require(
            "合计" in body
            and re.findall(r"[0-9]+", body.replace(",", "")) == ["1120"],
            "total",
        )
    charts = [x.chart for x in second.shapes if x.has_chart]
    require(
        len(charts) == 1
        and charts[0].chart_type == XL_CHART_TYPE.COLUMN_CLUSTERED,
        "native chart",
    )
    chart = charts[0]
    require(
        len(chart.series) == 1
        and [x.label for x in chart.plots[0].categories] == ["华东", "华南"]
        and tuple(chart.series[0].values) == (320, 800),
        "chart data",
    )
    from io import BytesIO

    book = load_workbook(
        BytesIO(chart.part.chart_workbook.xlsx_part.blob),
        read_only=True,
        data_only=True,
    )
    try:
        require(
            list(book.active.iter_rows(min_row=2, max_col=2, values_only=True))
            == [("华东", 320), ("华南", 800)],
            "embedded chart workbook",
        )
    finally:
        book.close()


def prepare(root):
    """Keep the manifest outside the per-turn disposable folders."""
    root.mkdir(parents=True, exist_ok=False)
    manifest = {}
    for key, (source, prompt, output) in CASES.items():
        folder = root / key
        folder.mkdir()
        path = folder / source
        if source.endswith(".pptx"):
            example_slides(path)
        elif source.endswith(".docx"):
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
        if key == "ppt-read":
            require(json.loads(answer) == ["季度复盘", "地区销售额"], "titles")
        elif key == "ppt-no-action":
            require(answer == "华南", "chart answer")
        elif key.endswith("-read"):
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
    if output.endswith(".pptx"):
        check_slides(key, path)
    elif output.endswith(".docx"):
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
