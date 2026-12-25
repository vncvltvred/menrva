#!/usr/bin/env python3
"""Reproduce the pinned Munsell table from local source and license files, without importing or executing upstream Python."""

import ast
import hashlib
import sys
from pathlib import Path

source = Path(sys.argv[1]).read_bytes()
license = Path(sys.argv[2]).read_bytes()
if (
    hashlib.sha256(source).hexdigest()
    != "e3656c76f164d6e124d2c56a8449274ac3605390862066a5ab12a46a9cfdde1e"
):
    raise SystemExit("Unexpected pinned Munsell source SHA-256")
if (
    hashlib.sha256(license).hexdigest()
    != "cd9efcd4b6ac5218189d90ffc25f9766f8411e62c5526c452145e1cc8b19baf7"
):
    raise SystemExit("Unexpected pinned Colour license SHA-256")
assert b'__license__ = "BSD-3-Clause' in source
assert (
    b"Copyright 2013 Colour Developers" in license
    and b"Redistribution and use in source and binary forms" in license
)
tree = ast.parse(source)
nodes = [
    n
    for n in tree.body
    if isinstance(n, ast.AnnAssign)
    and isinstance(n.target, ast.Name)
    and n.target.id == "MUNSELL_COLOURS_REAL"
]
assert len(nodes) == 1 and isinstance(nodes[0].value, ast.Tuple)
hues = [
    p + q
    for q in ("R", "YR", "Y", "GY", "G", "BG", "B", "PB", "P", "RP")
    for p in ("2.5", "5", "7.5", "10")
]
rows = []
for node in nodes[0].value.elts:
    assert isinstance(node, ast.Tuple) and len(node.elts) == 2
    h, v, c = ast.literal_eval(node.elts[0])
    value = node.elts[1]
    assert (
        isinstance(value, ast.Call)
        and isinstance(value.func, ast.Attribute)
        and isinstance(value.func.value, ast.Name)
        and value.func.value.id == "np"
        and value.func.attr == "array"
        and len(value.args) == 1
        and not value.keywords
    )
    x, y, Y = ast.literal_eval(value.args[0])
    assert (
        h in hues and v in range(1, 10) and 2 <= c <= 254 and c % 2 == 0 and int(c) == c
    )
    assert x >= 0 and y > 0 and x + y <= 1.0001 and 0 < Y <= 100
    rows.append((hues.index(h), int(v) * 10, int(c), x, y, Y))
rows.sort(key=lambda r: r[:3])
assert len(rows) == 2734 == len({r[:3] for r in rows})
assert {r[0] for r in rows} == set(range(40))
assert {r[1] for r in rows} == set(range(10, 100, 10))
table = (
    "# Colour Developers, BSD-3-Clause; see munsell-data-LICENSE.txt and munsell-data-PROVENANCE.md\n# hue_index value_tenths chroma x y Y_raw_percent\n"
    + "".join(f"{h} {v} {c} {x:.4f} {y:.4f} {Y:.4f}\n" for h, v, c, x, y, Y in rows)
)
# No decimal precision loss relative to exact shipped float tokens.
for row, line in zip(rows, table.splitlines()[2:]):
    parsed = line.split()
    assert (
        tuple(map(int, parsed[:3])) == row[:3]
        and tuple(map(float, parsed[3:])) == row[3:]
    )
out = Path(__file__).resolve().parent.parent / "crates/core/src"
if (
    hashlib.sha256(table.encode()).hexdigest()
    != "ad40ee5821ffd586485ba0abc721f5895c8e93d8f790e41ece299410f5d8bfe5"
):
    raise SystemExit("Unexpected generated table SHA-256")
(out / "munsell-real.tsv").write_text(table)
(out / "munsell-data-LICENSE.txt").write_bytes(license)
commit = "0c6f868c4b5c5ae861f868ba8015be3abf0f92f0"
sha = lambda b: hashlib.sha256(b).hexdigest()
meta = f"""# Munsell data provenance
Colour Developers, Copyright 2013, BSD-3-Clause (full unmodified license in munsell-data-LICENSE.txt).
Derived numeric table from Colour v0.4.6, immutable commit {commit}.
Source https://github.com/colour-science/colour/blob/{commit}/colour/notation/datasets/munsell/real.py
Source SHA256 {sha(source)}
License SHA256 {sha(license)}
Generated TSV SHA256 {sha(table.encode())}
2,734 chromatic renotation entries, exact data values; sorted by canonical H/V/C, no synthetic chromatic rows.
Historical scientific provenance: Newhall, Nickerson, Judd (1943), JOSA 33 pp 385-418, https://opg.optica.org/josa/abstract.cfm?uri=josa-33-7-385 ; RIT Munsell Color Science Lab https://www.rit.edu/science/munsell-color-science-lab-educational-resources .
The renotation includes estimated target surface colors, not photographs or measured physical chips. Raw xyY is Illuminant C (2 degree observer), MgO-relative percent luminance. Display preview uses one 0.975 correction, Bradford C to D65, sRGB OETF and gamut flag before channel clipping. N0–N10 are separately calculated ideal neutrals via corrected luminance quintic (Centore 2011 Eq.12 https://www.munsellcolorscienceforpainters.com/ColourSciencePapers/OpenSourceInverseRenotationArticle.pdf), not extra source rows.
Nearest display matching is deterministic CIEDE2000 on quantized 8-bit sRGB display Lab (D65); no physical pigment identity guarantee. Software formula references: https://www.w3.org/TR/css-color-4/ and https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/ .
No implied endorsement by Colour Developers or Munsell/RIT.
"""
(out / "munsell-data-PROVENANCE.md").write_text(meta)
print(meta)
