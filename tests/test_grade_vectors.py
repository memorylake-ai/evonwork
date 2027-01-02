"""Check the native grader's inputs and answers against pinned Exercism suites."""

import ast
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VECTORS = ROOT / "desktop/core/src/grading.json"
SUITES = {
    "bowling": "6b9a80b6835828f575ce0aba66876850f75c59f764014ac509fe1df7e3a9ee20",
    "transpose": "7ac879485ac2de3e925a39b0ebe65788543491625b0931bd08b450293e1f681b",
    "wordy": "3c8bf5b17e14c8f8953107c0ae9600be0c0d96e578cf442526dbedf0c57889da",
}


def cases(task):
    """Project only these reviewed test shapes, without executing test code."""
    source = (
        ROOT / "src/evoninfer/data/aider" / task / "tests.txt"
    ).read_bytes()
    assert hashlib.sha256(source).hexdigest() == SUITES[task]
    tests = [
        node
        for node in ast.walk(ast.parse(source))
        if isinstance(node, ast.FunctionDef) and node.name.startswith("test_")
    ]
    for test in sorted(tests, key=lambda t: t.name):
        row = {"name": test.name}
        first, last = test.body[0], test.body[-1]
        if task == "transpose":
            row["input"] = ast.literal_eval(first.value)
            row["value"] = ast.literal_eval(test.body[1].value)
        elif task == "wordy":
            if isinstance(first, ast.With):
                row["input"] = ast.literal_eval(first.body[0].value.args[0])
                row["error"] = ast.literal_eval(last.value.args[1])
            else:
                call, expected = first.value.args
                row["input"] = ast.literal_eval(call.args[0])
                row["value"] = ast.literal_eval(expected)
        else:
            row["input"] = ast.literal_eval(first.value)
            if isinstance(last, ast.With):
                call = last.body[0].value
                if call.func.attr == "roll":
                    row["extra"] = ast.literal_eval(call.args[0])
                row["error"] = "exception with message"
            else:
                row["value"] = ast.literal_eval(last.value.args[1])
        yield row


def test_rust_grading_vectors():
    expected = {name: list(cases(name)) for name in SUITES}
    assert json.loads(VECTORS.read_text()) == expected
