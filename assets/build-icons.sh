#!/bin/sh
# Cuts Material Symbols (15 MB) down to the glyphs named anywhere in the shell's code.
cd "$(dirname "$0")" && exec python3 - <<'PY'
import re, pathlib
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from fontTools import subset
src = "MaterialSymbolsRounded.ttf"
text = "\n".join(p.read_text() for p in pathlib.Path("../src").glob("**/*.rs"))
words = set(re.findall(r'(?:"|material:)([a-z][a-z0-9_]{2,40})"', text))
known = set(TTFont(src, lazy=True).getGlyphOrder())
names = sorted(words & known)
for out, fill, family in (("icons.ttf", 0, "Macshell Icons"), ("icons-filled.ttf", 1, "Macshell Icons Filled")):
    f = instancer.instantiateVariableFont(TTFont(src), {"FILL": fill, "GRAD": 0, "opsz": 24, "wght": 400 + 100 * fill})
    o = subset.Options(); o.layout_features = ["*"]; o.layout_closure = False; o.glyph_names = False; o.name_IDs = ["*"]
    s = subset.Subsetter(o); s.populate(text="abcdefghijklmnopqrstuvwxyz0123456789_", glyphs=names); s.subset(f)
    for r in f["name"].names:
        if r.nameID in (1, 3, 4, 16): r.string = family
        elif r.nameID == 6: r.string = family.replace(" ", "")
        elif r.nameID in (2, 17): r.string = "Regular"
    f["OS/2"].usWeightClass = 400
    f.save(out)
print(len(names), "icons:", " ".join(names))
PY
