"""Makes the app icon (from tools/mass-move.svg) and the trimmed icon fonts.

    python3 -I tools/make_icons.py [folder with MSR.ttf and MSR.codepoints]

Without the folder only the app icon is made. MSR.ttf is the variable font
"Material Symbols Rounded" from github.com/google/material-design-icons, which
is too big for this repository. Needs rsvg-convert, Pillow and fontTools.
"""
import io
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
assets = root / "assets"

NAMES = """folder_open drive_file_move arrow_forward bookmark bookmark_add history delete movie
image music_note description folder_zip edit check_circle error stop open_in_new update download restart_alt search""".split()


def app_icon():
    from PIL import Image

    def draw(size):
        # Drawn four times larger and then reduced, so that small sizes stay clean.
        cmd = ["rsvg-convert", "-w", str(size * 4), "-h", str(size * 4), str(root / "tools" / "mass-move.svg")]
        png = subprocess.run(cmd, stdout=subprocess.PIPE, check=True).stdout
        return Image.open(io.BytesIO(png)).convert("RGBA").resize((size, size), Image.LANCZOS)

    draw(256).save(assets / "icon.png", optimize=True)
    draw(512).save(assets / "mass-move.png", optimize=True)
    sizes = (16, 24, 32, 48, 64, 128, 256)
    frames = [draw(s) for s in sizes]
    frames[-1].save(assets / "icon.ico", sizes=[(s, s) for s in sizes], append_images=frames[:-1])


def icon_fonts(folder):
    from fontTools import subset
    from fontTools.ttLib import TTFont
    from fontTools.varLib import instancer

    codes = dict(line.split() for line in open(folder / "MSR.codepoints") if line.strip())
    for fill, out in ((0, "icons.ttf"), (1, "icons_fill.ttf")):
        font = TTFont(folder / "MSR.ttf")
        s = subset.Subsetter(subset.Options(layout_features=[], notdef_outline=True))
        s.populate(unicodes=[int(codes[n], 16) for n in NAMES])
        s.subset(font)
        instancer.instantiateVariableFont(font, dict(FILL=fill, GRAD=0, opsz=24, wght=500)).save(assets / out)
    with open(root / "src" / "icons.rs", "w") as f:
        f.write("//! Made by tools/make_icons.py.\n\n")
        for n in NAMES:
            f.write(f'pub const {n.upper()}: &str = "\\u{{{codes[n]}}}";\n')


app_icon()
if len(sys.argv) > 1:
    icon_fonts(Path(sys.argv[1]))
