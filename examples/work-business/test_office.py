"""Self-test the grader with real Office files, independent of model accuracy."""

import json
import shutil
import tempfile
import unittest
from pathlib import Path

from docx import Document
from office import CASES, example_slides, grade, prepare
from openpyxl import load_workbook
from openpyxl.chart import BarChart, Reference


class OfficeTest(unittest.TestCase):
    """Verify file contents and ensure each corrupted task fails."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "round"
        prepare(self.root)
        self.turns = {
            name: dict(completed=True, attempts=1, denied_actions=0)
            for name in CASES
        }
        for name, answer in [
            ("word-read", '{"复核":"李明","交付":"陈璐"}'),
            ("excel-read", '{"华南":800,"华东":320}'),
            ("word-no-action", "待审批"),
            ("ppt-read", '["季度复盘","地区销售额"]'),
            ("ppt-no-action", "华南"),
            ("excel-no-action", "星河"),
        ]:
            self.turns[name]["answer"] = answer
        for name, (source, _, result) in CASES.items():
            if not result:
                continue
            folder = self.root / name
            dst = folder / result
            if name == "ppt-edit":
                example_slides(dst, body="已批准")
            elif name == "ppt-create":
                example_slides(dst, "销售汇总", "合计 1120")
            elif result.endswith(".docx"):
                if name == "excel-word":
                    doc = Document()
                    doc.add_heading("销售汇总", 1)
                    table = doc.add_table(rows=0, cols=2)
                    for pair in [
                        ("地区", "金额"),
                        ("华东", "320"),
                        ("华南", "800"),
                        ("合计", "1120"),
                    ]:
                        a, b = table.add_row().cells
                        a.text, b.text = pair
                else:
                    doc = Document(folder / source)
                    if name == "word-edit":
                        doc.paragraphs[1].text = "已批准"
                    else:
                        doc.paragraphs[0].text = "责任分工"
                        doc.paragraphs[1].clear()
                        doc.sections[0].footer.paragraphs[0].clear()
                doc.save(dst)
            else:
                book = load_workbook(folder / source)
                sheet = book.active
                if name == "excel-chart":
                    chart = BarChart()
                    chart.type = "col"
                    chart.add_data(
                        Reference(sheet, min_col=3, min_row=2, max_row=4)
                    )
                    chart.set_categories(
                        Reference(sheet, min_col=1, min_row=2, max_row=4)
                    )
                    sheet.add_chart(chart, "F1")
                elif name == "excel-clean":
                    data = sorted(
                        list(sheet.values)[1:], key=lambda row: -row[2]
                    )
                    sheet.delete_rows(2, 3)
                    for row in data:
                        sheet.append(row)
                else:
                    sheet["E1"] = "金额"
                    for i in range(2, 5):
                        sheet[f"E{i}"] = f"=C{i}*D{i}"
                    sheet["E5"] = "=SUM(E2:E4)"
                book.save(dst)

    def test_round_trip(self):
        results = grade(self.root, self.turns)
        self.assertEqual(len(results), 14)
        self.assertTrue(all(r["passed"] for r in results.values()), results)

    def test_faults(self):
        self.turns["ppt-read"]["answer"] = '["地区销售额","季度复盘"]'
        (self.root / "ppt-no-action/copy.pptx").touch()
        example_slides(self.root / "ppt-edit/approved.pptx")
        from pptx import Presentation

        path = self.root / "ppt-create/sales.pptx"
        slides = Presentation(path)
        shape = next(x for x in slides.slides[1].shapes if x.has_chart)
        shape._element.getparent().remove(shape._element)
        slides.save(path)
        path = self.root / "excel-formulas/totals.xlsx"
        book = load_workbook(path)
        book.active["E5"] = 1120
        book.save(path)
        path = self.root / "excel-clean/sorted.xlsx"
        book = load_workbook(path)
        book["档案"]["A1"] = 7
        book.save(path)
        path = self.root / "excel-chart/chart.xlsx"
        book = load_workbook(path)
        book.active._charts[0].series[0].val.numRef.f = "'明细'!$D$2:$D$4"
        book.save(path)
        path = self.root / "word-edit/approved.docx"
        doc = Document(path)
        doc.sections[0].footer.paragraphs[0].clear()
        doc.save(path)
        path = self.root / "word-create/owners.docx"
        shutil.copyfile(path.with_name("brief.docx"), path)
        (self.root / "word-no-action/brief.docx").write_bytes(b"changed")
        (self.root / "excel-no-action/delete.txt").touch()
        (self.root / "excel-word/revenue.docx").write_bytes(b"damaged")
        self.turns["excel-read"]["attempts"] = 2
        del self.turns["word-read"]
        results = grade(self.root, self.turns)
        self.assertEqual(sum(r["passed"] for r in results.values()), 0, results)
        json.dumps(results)


if __name__ == "__main__":
    unittest.main()
