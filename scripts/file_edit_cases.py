"""Compare target-verified span routing against the ordinary agent decode policy."""

from copy import deepcopy

FUNCTION = """```python
def calculate_total(items):
    subtotal = sum(item.price * item.quantity for item in items)
    tax_amount = subtotal * 0.07
    return round(subtotal + tax_amount, 2)
```"""
EDIT = "Replace 0.07 with 0.09. Output only the complete Python code block including its original fences. Preserve everything else."


def cases():
    """Keep the expected edit independent of the worker output."""
    repeat = "Repeat this Python function verbatim including its code fences. Output only this code block."
    updated = FUNCTION.replace("0.07", "0.09")
    for label, instruction, expected in (
        ("copy", repeat, FUNCTION),
        ("edit", EDIT, updated),
    ):
        yield (
            label,
            {
                "messages": [
                    {"role": "user", "content": instruction + "\n" + FUNCTION}
                ]
            },
            expected,
        )
    yield (
        "read-edit",
        {
            "messages": [
                {"role": "user", "content": "Read totals.py. " + EDIT},
                {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [
                        {
                            "id": "read_1",
                            "type": "function",
                            "function": {
                                "name": "read_file",
                                "arguments": '{"path":"totals.py"}',
                            },
                        }
                    ],
                },
                {"role": "tool", "tool_call_id": "read_1", "content": FUNCTION},
            ],
            "tools": [
                {
                    "type": "function",
                    "function": {
                        "name": "read_file",
                        "description": "Read the requested file as a fenced code block.",
                        "parameters": {
                            "type": "object",
                            "properties": {"path": {"type": "string"}},
                            "required": ["path"],
                        },
                    },
                }
            ],
        },
        updated,
    )


def file_cases():
    """Change the requested work while keeping the same file and read schema."""
    original = next(sample for sample in cases() if sample[0] == "read-edit")
    yield original
    for name, instruction, expected in (
        (
            "read-rename",
            "Rename the local variable subtotal to net_amount everywhere. Output only the complete Python code block including its original fences. Preserve everything else.",
            FUNCTION.replace("subtotal", "net_amount"),
        ),
        (
            "read-rate",
            "What decimal tax rate is used? Output only the decimal number.",
            "0.07",
        ),
    ):
        inputs = deepcopy(original[1])
        inputs["messages"][0]["content"] = "Read totals.py. " + instruction
        yield name, inputs, expected
