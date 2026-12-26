#!/bin/sh
# Cuts Material Symbols (15 MB) down to the glyphs named anywhere in the shell's code.
cd "$(dirname "$0")" && exec python3 - <<'PY'
import re, pathlib
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from fontTools import subset
src = "MaterialSymbolsRounded.ttf"
text = "\n".join(p.read_text() for p in pathlib.Path("../src").rglob("*.rs"))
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
# The same for Omarchy, whose icons are those of a Nerd Font (Material Design Icons and Font Awesome)
nerd = pathlib.Path("/usr/share/fonts/TTF/MesloLGSNerdFontPropo-Regular.ttf")
if nerd.exists():
    f = TTFont(nerd)
    codes = [int(c, 16) for c in re.findall(r"u\{([0-9a-f]+)\}", pathlib.Path("../src/nerd.rs").read_text())]
    print("missing in the Nerd Font:", [hex(c) for c in codes if c not in f.getBestCmap()])
    box = f["glyf"][f.getBestCmap()[0xf035b]]
    o = subset.Options(); o.name_IDs = ["*"]; o.hinting = False
    s = subset.Subsetter(o); s.populate(unicodes=codes); s.subset(f)
    # Lines as high as an icon and around its middle, so it is centred like the others
    mid, half = (box.yMax + box.yMin) // 2, (box.yMax - box.yMin) * 5 // 9
    for t, up, down in ((f["hhea"], "ascent", "descent"), (f["OS/2"], "sTypoAscender", "sTypoDescender")):
        setattr(t, up, mid + half); setattr(t, down, mid - half)
    f["hhea"].lineGap = f["OS/2"].sTypoLineGap = 0
    for r in f["name"].names:
        if r.nameID in (1, 3, 4, 16): r.string = "Macshell Nerd"
        elif r.nameID == 6: r.string = "MacshellNerd"
        elif r.nameID in (2, 17): r.string = "Regular"
    print("nerd", box.yMin, box.yMax, box.xMin, box.xMax, f["head"].unitsPerEm)
    f.save("icons-nerd.ttf")
print(len(names), "icons:", " ".join(names))
PY
