#!/usr/bin/env python3
"""Encode staged absolute paths as quoted YAML scalars; no shell interpolation."""
import json
import re
import sys
from pathlib import Path

def render(template: str, stage: str) -> str:
    if not Path(stage).is_absolute() or any(c in stage for c in "\x00\n\r"):
        raise ValueError("stage must be an absolute, single-line path")
    token = "${STAGE}"
    count = 0
    result = []
    for line in template.splitlines(keepends=True):
        match = re.fullmatch(r"(\s*- src: )\$\{STAGE\}(/[^\r\n]+)(\r?\n)?", line)
        if match:
            prefix, suffix, end = match.groups()
            result.append(prefix + json.dumps(stage + suffix, ensure_ascii=False) + (end or ""))
            count += 1
        elif token in line and not line.lstrip().startswith("#"):
            raise ValueError("unexpected STAGE template usage")
        else:
            result.append(line)
    if count != 4:
        raise ValueError(f"expected four staged source paths; found {count}")
    return "".join(result)

if __name__ == "__main__":
    source, stage, destination = sys.argv[1:]
    text = render(Path(source).read_text(), stage)
    Path(destination).write_text(text, encoding="utf-8")
