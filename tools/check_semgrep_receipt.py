#!/usr/bin/env python3
"""Reject absent, empty-target or invalid Semgrep CE scan receipts."""

import argparse
import json
from pathlib import Path


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check(report, sarif):
    require(isinstance(report, dict), "expected a Semgrep JSON object")
    require(report.get("version") == "1.190.0", "unexpected Semgrep version")
    paths = report.get("paths", {}).get("scanned")
    require(isinstance(paths, list) and paths and all(isinstance(path, str) for path in paths),
            "Semgrep did not scan any source paths")
    require(report.get("errors") == [], "Semgrep reported analysis errors")
    require(isinstance(report.get("results"), list), "missing Semgrep findings inventory")
    require(isinstance(sarif, dict) and sarif.get("version") == "2.1.0",
            "expected SARIF 2.1.0")
    runs = sarif.get("runs")
    require(isinstance(runs, list) and runs, "missing SARIF analysis run")
    for run in runs:
        driver = run.get("tool", {}).get("driver", {})
        require(driver.get("name") == "Semgrep OSS", "expected Semgrep OSS tool identity")
        require(isinstance(run.get("results"), list), "missing SARIF findings inventory")
        require(all(invocation.get("executionSuccessful") is True for invocation in run.get("invocations", [])),
                "SARIF indicates a failed analysis")
    print(f"Semgrep CE scanned {len(paths)} paths and reported {len(report['results'])} findings.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("sarif", type=Path)
    args = parser.parse_args()
    check(json.loads(args.report.read_text()), json.loads(args.sarif.read_text()))


if __name__ == "__main__":
    main()
