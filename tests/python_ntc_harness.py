#!/usr/bin/env python3
"""Strict NTC Templates test harness for Google's Python textfsm.

Discovers all test cases in the ntc-templates repository, runs them
through Google's textfsm parser, and reports results with strict
field-by-field comparison against the YAML expected output.

Usage:
    python3 python_ntc_harness.py /path/to/ntc-templates [--textfsm-path /path/to/textfsm]
"""

import argparse
import io
import os
import sys
import traceback
from pathlib import Path

import yaml


def discover_test_cases(tests_dir, templates_dir):
    """Discover all .raw/.yml test case pairs and their templates.

    Test layout: tests/{platform}/{command}/{platform}_{command}[suffix].raw
    Template:    ntc_templates/templates/{platform}_{command}.textfsm

    The template is derived from the directory path, not the filename,
    so that suffixed test files (e.g. cisco_ios_show_arp2.raw) correctly
    map to the base template (cisco_ios_show_arp.textfsm).
    """
    test_cases = []
    tests_path = Path(tests_dir)

    for yml_path in sorted(tests_path.rglob("*.yml")):
        raw_path = yml_path.with_suffix(".raw")
        if not raw_path.exists():
            continue

        rel = yml_path.relative_to(tests_path)
        parts = rel.parts
        if len(parts) < 3:
            continue

        platform = parts[0]
        command = parts[1]
        template_name = f"{platform}_{command}.textfsm"
        template_path = Path(templates_dir) / template_name

        if not template_path.exists():
            continue

        test_cases.append(
            {
                "raw_path": str(raw_path),
                "yml_path": str(yml_path),
                "template_path": str(template_path),
                "template_name": template_name,
                "test_name": yml_path.stem,
            }
        )

    return test_cases


def normalize_expected(v):
    """Normalize a YAML value for comparison with textfsm output.

    YAML may deserialize values as int, float, or bool where textfsm
    always produces strings. This function converts to the string
    representation that textfsm would produce.
    """
    if v is None:
        return ""
    if isinstance(v, bool):
        # Python str(True) == "True", str(False) == "False"
        return str(v)
    if isinstance(v, (int, float)):
        # int/float → string, matching how textfsm captures digits
        return str(v)
    if isinstance(v, list):
        return [normalize_expected(item) for item in v]
    if isinstance(v, dict):
        return {str(k): normalize_expected(val) for k, val in v.items()}
    return str(v)


def normalize_actual(v):
    """Normalize a textfsm output value for comparison."""
    if v is None:
        return ""
    if isinstance(v, list):
        return [normalize_actual(item) for item in v]
    if isinstance(v, dict):
        return {str(k): normalize_actual(val) for k, val in v.items()}
    return str(v)


def values_match(actual, expected):
    """Compare an actual textfsm value with an expected YAML value."""
    a = normalize_actual(actual)
    e = normalize_expected(expected)

    if isinstance(e, list) and isinstance(a, list):
        if len(a) != len(e):
            return False
        return all(values_match(ai, ei) for ai, ei in zip(a, e))

    if isinstance(e, dict) and isinstance(a, dict):
        if set(a.keys()) != set(e.keys()):
            return False
        return all(str(a.get(k, "")) == str(e.get(k, "")) for k in e)

    return str(a) == str(e)


def format_value(v):
    """Format a value for display in error messages."""
    if isinstance(v, list):
        items = ", ".join(format_value(item) for item in v)
        return f"[{items}]"
    if isinstance(v, dict):
        items = ", ".join(f"{k!r}: {format_value(val)}" for k, val in v.items())
        return "{" + items + "}"
    return repr(str(v))


def run_test(test_case, textfsm_module):
    """Run a single test case. Returns (status, message).

    status is one of: "pass", "fail", "error"
    """
    template_path = test_case["template_path"]
    raw_path = test_case["raw_path"]
    yml_path = test_case["yml_path"]

    # Load expected output
    try:
        with open(yml_path, "r") as f:
            expected_data = yaml.safe_load(f)

        if expected_data is None or "parsed_sample" not in expected_data:
            return ("error", "YAML missing 'parsed_sample' key")

        expected = expected_data["parsed_sample"]
        if expected is None:
            expected = []
    except Exception as e:
        return ("error", f"YAML parse error: {e}")

    # Parse template
    try:
        with open(template_path, "r") as f:
            fsm = textfsm_module.TextFSM(f)
    except Exception as e:
        return ("error", f"Template parse error: {e}")

    # Parse raw input
    try:
        with open(raw_path, "r") as f:
            raw_input = f.read()

        result = fsm.ParseTextToDicts(raw_input)
    except Exception as e:
        return ("error", f"Parse error: {e}")

    # Compare results
    if len(result) != len(expected):
        return (
            "fail",
            f"row count: got {len(result)}, expected {len(expected)}",
        )

    for row_idx, (actual_row, expected_row) in enumerate(zip(result, expected)):
        # Lowercase keys: textfsm uses original case, YAML uses lowercase
        actual_lower = {k.lower(): v for k, v in actual_row.items()}

        for col_name, expected_val in expected_row.items():
            col_lower = col_name.lower()
            actual_val = actual_lower.get(col_lower, "")

            if not values_match(actual_val, expected_val):
                return (
                    "fail",
                    f"row {row_idx}, col '{col_name}': "
                    f"got {format_value(normalize_actual(actual_val))}, "
                    f"expected {format_value(normalize_expected(expected_val))}",
                )

    return ("pass", "")


def main():
    parser = argparse.ArgumentParser(
        description="Strict NTC Templates test harness (Python textfsm)"
    )
    parser.add_argument("ntc_templates", help="Path to ntc-templates directory")
    parser.add_argument(
        "--textfsm-path",
        help="Path to Google's textfsm source directory (added to sys.path)",
    )
    args = parser.parse_args()

    ntc_dir = Path(args.ntc_templates)
    templates_dir = ntc_dir / "ntc_templates" / "templates"
    tests_dir = ntc_dir / "tests"

    if not templates_dir.exists():
        print(f"Error: Templates directory not found: {templates_dir}", file=sys.stderr)
        sys.exit(1)
    if not tests_dir.exists():
        print(f"Error: Tests directory not found: {tests_dir}", file=sys.stderr)
        sys.exit(1)

    # Import textfsm
    if args.textfsm_path:
        sys.path.insert(0, args.textfsm_path)

    try:
        import textfsm as textfsm_module
    except ImportError:
        print(
            "Error: Could not import textfsm. Install it or use --textfsm-path.",
            file=sys.stderr,
        )
        sys.exit(1)

    # Discover test cases
    test_cases = discover_test_cases(tests_dir, templates_dir)
    print(f"Discovered {len(test_cases)} test cases\n")

    # Run tests
    passed = []
    failed = []
    errors = []

    for tc in test_cases:
        status, message = run_test(tc, textfsm_module)
        if status == "pass":
            passed.append(tc)
        elif status == "fail":
            failed.append((tc, message))
        else:
            errors.append((tc, message))

    total = len(test_cases)
    pass_rate = (len(passed) / total * 100) if total > 0 else 0

    # Report
    print("=" * 60)
    print(" Strict NTC Template Test Results (Python textfsm)")
    print("=" * 60)
    print(f"Total:     {total}")
    print(f"Passed:    {len(passed)}")
    print(f"Failed:    {len(failed)}")
    print(f"Errors:    {len(errors)}")
    print(f"Pass Rate: {pass_rate:.2f}%")
    print()

    if errors:
        print(f"--- Errors ({len(errors)}) ---")
        for tc, msg in errors:
            print(f"  {tc['template_name']} [{tc['test_name']}]: {msg}")
        print()

    if failed:
        print(f"--- Failures ({len(failed)}) ---")
        for tc, msg in failed:
            print(f"  {tc['template_name']} [{tc['test_name']}]: {msg}")
        print()

    print("=" * 60)

    # Exit with non-zero if any failures or errors
    if failed or errors:
        sys.exit(1)


if __name__ == "__main__":
    main()
