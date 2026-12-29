"""Hardware matrix and tool grading for EvonWork clients."""

from evoninfer import mac_profiles, paged_model


def device_plan(host):
    """Choose only the local Mac's default profile, never the reference sweep."""
    physical = host.get("ram_bytes") or 0
    if not paged_model.metal_available(host) or physical % (1 << 30):
        raise ValueError(
            "This study requires a physical Apple silicon Mac with a detected GPU."
        )
    plan = mac_profiles.recommend(
        host, physical * 3 // 4, native=True, paged=True, sparse=True
    )
    if not plan or not plan["device"]["listed"]:
        raise ValueError(
            "No reviewed profile for this chip and memory combination."
        )
    return {
        plan["id"]: (
            physical >> 30,
            plan["variant"],
            plan["draft"],
            plan["context"],
        )
    }


def _models(profiles):
    for _, variant, draft, _ in profiles.values():
        yield "target" if variant == "MLX Q4" else variant
        if draft:
            yield "draft"


def grade(batch, expected):
    """Allow listed alternatives or defined omissions, with no extra arguments."""
    if len(batch) != 1:
        return "call-count"
    _, name, values = batch[0]
    if name != next(iter(expected)).replace(".", "_"):
        return "function"
    alternatives = next(iter(expected.values()))
    if not isinstance(values, dict) or values.keys() - alternatives.keys():
        return "extra-argument"
    for name, allowed in alternatives.items():
        if name not in values:
            if "" not in allowed:
                return "missing-argument"
        elif not any(equal(values[name], option) for option in allowed):
            return "argument-value"
    return "pass"


def equal(actual, expected):
    """Reject booleans masquerading as numbers and keep JSON list order."""
    if type(actual) in (float, int):
        return type(expected) in (float, int) and actual == expected
    if type(actual) is not type(expected):
        return False
    if isinstance(actual, list):
        return len(actual) == len(expected) and all(
            equal(x, y) for x, y in zip(actual, expected, strict=True)
        )
    if isinstance(actual, dict):
        return actual.keys() == expected.keys() and all(
            equal(actual[k], v) for k, v in expected.items()
        )
    return actual == expected
