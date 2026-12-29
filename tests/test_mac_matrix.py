"""Guard Mac selection, actual resource boundaries and paired tool scoring."""

from pathlib import Path

import pytest

from evoninfer import mac_profiles, paged_model

GIB = 1 << 30


def test_all_catalog_rows_use_the_work_selector():
    rows = list(mac_profiles.profiles())
    assert len(rows) == len({(r["chip"], r["ram"]) for r in rows}) == 55
    assert len({r["chip"] for r in rows}) == 20
    for row in rows:
        size = row["ram"]
        assert row["budget"] == size * 0.75
        assert row["context"] == 32768
        assert row["profile"] == "iq1"
        assert row["engine"] == "EvonMaxInfer · Metal"
        assert row["reference"].startswith("https://")
        assert row["family"] in range(7, 12)


@pytest.mark.parametrize(
    ("chip", "size", "family", "cpu", "listed"),
    [
        ("M1", 16, 7, "Dot product", True),
        ("M2 Max", 96, 8, "INT8 matrix", True),
        ("M3", 32, 9, "INT8 matrix", False),
        ("M4", 16, 9, "SME if available", True),
        ("M5 Ultra", 256, 10, "SME if available", True),
        ("M6", 24, 11, "SME if available", True),
        ("M99 Pro", 32, None, "Automatic", False),
    ],
)
def test_device_metadata_never_enables_unsupported_instructions(
    chip, size, family, cpu, listed
):
    host = dict(chip="Apple " + chip, ram_bytes=size * GIB)
    assert mac_profiles.chip_info(host) == dict(
        chip=chip, family=family, cpu=cpu, listed=listed
    )


def test_custom_limits_and_unavailable_readers():
    def select(size, cap, limit=0, cores=12, **options):
        host = dict(
            chip="Apple M2 Max",
            arch="arm64",
            os="macOS 26",
            gpu_cores=cores,
            ram_bytes=size * GIB,
        )
        return mac_profiles.recommend(
            host,
            cap * GIB,
            metal_limit=limit * GIB,
            **(dict(native=True, paged=True, sparse=True) | options),
        )

    assert select(16, 13) is None
    assert select(16, 11) is None
    assert select(16, 12, cores=0) is None
    assert select(16, 12, paged=False) is None
    assert select(32, 24, sparse=False)["variant"] == paged_model.VARIANT
    for size in (16, 32, 48, 64, 96):
        cap = size * 3 // 4
        assert select(size, cap, 11) is None
        assert select(size, cap, paged=False) is None
        for limit in (12, cap):
            plan = select(size, cap, limit, native=False)
            assert plan["id"] == "iq1" and not plan["draft"]
            assert plan["context"] == 32768
            assert plan["engine_provider"] == "evonmaxinfer"


def test_tool_grade_checks_order_types_and_omissions(monkeypatch):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    from measure_mac_tools import grade

    expected = {
        "work.run": {"n": [1], "options": [["a", "b"]], "dry": ["", True]}
    }
    args = dict(n=1, options=["a", "b"])
    assert grade([], expected) == "call-count"
    assert grade([("1", "work_run", args)], expected) == "pass"
    assert (
        grade([("1", "work_run", args | dict(dry=1))], expected)
        == "argument-value"
    )
    assert (
        grade([("1", "work_run", args | dict(n=True))], expected)
        == "argument-value"
    )
    assert (
        grade([("1", "work_run", args | dict(options=["b", "a"]))], expected)
        == "argument-value"
    )
    assert (
        grade([("1", "work_run", args | dict(t=1))], expected)
        == "extra-argument"
    )
    assert grade([("1", "work_run", {})], expected) == "missing-argument"
    assert grade([("1", "run", args)], expected) == "function"


def test_each_physical_run_only_needs_the_selected_weights(monkeypatch):
    monkeypatch.syspath_prepend(
        str(Path(__file__).resolve().parents[1] / "scripts")
    )
    import measure_mac_matrix as study

    for row in mac_profiles.profiles():
        host = dict(
            arch="arm64",
            os="macOS 26",
            chip="Apple " + row["chip"],
            gpu_cores=10,
            ram_bytes=row["ram"] * GIB,
        )
        plan = study.device_plan(host)
        assert list(plan) == [row["profile"]]
        tier, variant, draft, context = plan[row["profile"]]
        assert tier == row["ram"] and context == row["context"]
        assert not draft
        assert list(study._models(plan)) == [variant] == [paged_model.VARIANT]
    for invalid in [
        dict(chip="Apple M99"),
        dict(gpu_cores=None),
        dict(ram_bytes=8 * GIB),
    ]:
        with pytest.raises(ValueError):
            study.device_plan(host | invalid)


def test_pre_lts_website_preserves_measured_policy(monkeypatch):
    root = Path(__file__).resolve().parents[1]
    monkeypatch.syspath_prepend(str(root / "scripts"))
    import export_mac_matrix

    legacy = list(export_mac_matrix.historical_rows())
    assert len(legacy) == 55
    for row in legacy:
        ram = row["ram"]
        assert row["context"] == (
            65536 if ram >= 96 else 32768 if ram >= 64 else 16384
        )
        assert row["profile"] == (
            "q4-draft"
            if ram >= 64
            else "q4"
            if ram >= 48
            else "iq2"
            if ram >= 32
            else "iq1"
        )
        assert ("Splash" in row["engine"]) == (ram < 48)
    export_mac_matrix.export(root / "website")
