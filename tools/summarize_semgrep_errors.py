#!/usr/bin/env python3
"""Print only aggregate error counts after a failed Semgrep CE scan or receipt."""

import json
import sys
from pathlib import Path


def summarize(path):
    # Bound this optional diagnostic only. Never echo JSON, filenames or exceptions.
    limit = 32 * 1024 * 1024
    try:
        with path.open("rb") as source:
            raw = source.read(limit + 1)
        if len(raw) > limit:
            return "Semgrep error counts unavailable (report exceeds 32 MiB)."
        report = json.loads(raw)
    except (OSError, ValueError, RecursionError, MemoryError):
        return "Semgrep error counts unavailable (missing or unreadable JSON)."
    if not isinstance(report, dict) or report.get("version") != "1.190.0":
        return "Semgrep error counts unavailable (unexpected report version)."
    errors = report.get("errors")
    if not isinstance(errors, list):
        return "Semgrep error counts unavailable (missing error inventory)."

    # Count records, not locations. PartialParsing carries an array of source spans.
    syntax = lexical = partial = code3 = 0
    for error in errors:
        if isinstance(error, dict) and error.get("code") == 3:
            code3 += 1
        match error:
            case {"type": "Syntax error"}:
                syntax += 1
            case {"type": "Lexical error"}:
                lexical += 1
            case {"type": ["PartialParsing", list()]}:
                partial += 1
    other = len(errors) - syntax - lexical - partial
    return (f"Semgrep error records={len(errors)} (code 3={code3}) "
            f"syntax={syntax} lexical={lexical} partial={partial} other={other}")


if __name__ == "__main__":
    print(summarize(Path(sys.argv[1])))
