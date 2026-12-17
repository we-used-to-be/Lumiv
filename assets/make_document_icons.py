"""Render the original SVG masters to PNG-backed Windows icon groups.

Requires Python/Pillow and Inkscape. This is a developer tool; neither package
is required at runtime. Files from the supplied visual references are not used.
"""
from io import BytesIO
from pathlib import Path
from struct import pack
from subprocess import run
from sys import argv
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
from PIL import Image, ImageDraw, ImageFont

ASSETS = Path(__file__).resolve().parent
SIZES = (16, 24, 32, 48, 64, 128, 256)
APP_SIZES = (16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 60, 64, 72, 96, 128, 256)
STEMS = ("document-photo", "document-video", "lumiv")


def mark_svg():
    # Shared artwork without the white Explorer plate or the plate's halo.
    # The viewBox frames the same two cards more tightly for the title bar.
    ns = "http://www.w3.org/2000/svg"
    ET.register_namespace("", ns)
    root = ET.parse(ASSETS/"lumiv.svg").getroot()
    defs = root.find(f"{{{ns}}}defs")
    mark = next(x for x in root.iter() if x.get("id") == "lumiv-mark")
    assert defs is not None
    source = ET.Element(f"{{{ns}}}svg", {"viewBox": "70 73 380 380",
                                         "width": "1024", "height": "1024"})
    # Keep precisely the card gradients, clipping and shadows. No base layer.
    for item in list(defs):
        if item.get("id") in {"base", "halo", "frame", "base-shadow", "plate",
                              "film-shadow", "photo-shadow"}:
            defs.remove(item)
    for parent in mark.iter():
        for item in list(parent):
            if item.get("filter") in {"url(#film-shadow)", "url(#photo-shadow)"}:
                parent.remove(item)
            if item.get("stroke") == "url(#film-rim)":
                item.set("stroke-width", "1.25")
            if item.get("stroke") == "url(#photo-rim)":
                item.set("stroke-width", "1.45")
    source.append(defs)
    source.append(mark)
    ET.indent(source, space="  ")
    (ASSETS/"lumiv-mark.svg").write_bytes(ET.tostring(source, encoding="utf-8")+b"\n")


def taskbar_svg():
    # Center the approved card-only markup in a shell-sized square, covering
    # ~89% of the frame's width. Leave the already approved title/launch
    # artwork and Explorer's white plate in their separate resources.
    path = ASSETS/"lumiv-mark.svg"
    xml = path.read_bytes()
    frame = b'viewBox="70 73 380 380"'
    if xml.count(frame) != 1:
        raise ValueError("Unexpected in-app icon framing")
    data = xml.replace(frame, b'viewBox="62.5 65.5 395 395"')
    (ASSETS/"lumiv-taskbar.svg").write_bytes(data)



def current_group(stem):
    with Image.open(ASSETS/f"{stem}.ico") as art:
        return {n: art.ico.getimage((n,n)).convert("RGBA") for n in SIZES}

def raster(stem, temporary):
    out = temporary / f"{stem}.png"
    run(["inkscape", str(ASSETS/f"{stem}.svg"), "--export-width=1024",
         f"--export-filename={out}"], check=True)
    with Image.open(out) as source:
        art = source.convert("RGBA")
    sizes = APP_SIZES if stem.startswith("lumiv") else SIZES
    sample = Image.Resampling.BOX if stem in ("lumiv-mark", "lumiv-taskbar") else Image.Resampling.LANCZOS
    return {n: art.resize((n,n), sample) for n in sizes}


def group(stem, layers):
    pngs = []
    sizes = tuple(layers)
    for n in sizes:
        stream = BytesIO()
        layers[n].save(stream, format="PNG")
        pngs.append(stream.getvalue())
    offset = 6 + 16*len(sizes)
    ico = pack("<HHH", 0, 1, len(sizes))
    for n, png in zip(sizes, pngs):
        ico += pack("<4B2H2I", n%256, n%256, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
    (ASSETS/f"{stem}.ico").write_bytes(ico+b"".join(pngs))


def preview(layers, dest):
    canvas = Image.new("RGB", (1040, 700), "#e7edf6")
    d = ImageDraw.Draw(canvas)
    h1=ImageFont.truetype("DejaVuSans.ttf",29)
    h2=ImageFont.truetype("DejaVuSans.ttf",17)
    label=ImageFont.truetype("DejaVuSans.ttf",12)
    d.text((35,22),"Lumiv  /  Icon collection",font=h1,fill="#253450")
    d.text((36,63),"Vector redraws and native-size renderings",font=h2,fill="#546884")
    names=["Image file","Video file","Lumiv.exe","In-app mark"]
    for i,label_ in enumerate(names):
        x=26+i*249
        d.rounded_rectangle((x,112,x+239,355),radius=20,fill="#18212e" if i==3 else "#f7fafe")
        icon=layers[i][256].resize((185,185),Image.Resampling.LANCZOS)
        canvas.paste(icon,(x+27,129),icon)
        d.text((x+119,327),label_,font=h2,anchor="mm",fill="#e2eaf9" if i==3 else "#283c57")
    for mode,(x,bg,fg) in enumerate([
            (27,"#f7fafe","#384b64"),(524,"#202935","#e2eaf9")]):
        d.rounded_rectangle((x,371,x+489,679),radius=19,fill=bg)
        d.text((x+22,389),["LIGHT","DARK"][mode],font=label,fill=fg)
        for row,label_ in enumerate(names):
            y=420+row*58
            d.text((x+22,y+22),label_,font=label,fill=fg)
            for j,n in enumerate(SIZES[:4]):
                icon=layers[row][n]
                xx=x+169+j*87
                canvas.paste(icon,(xx-n//2,y+20-n//2),icon)
                if row==3:
                    d.text((xx,y+53),f"{n}px",font=label,anchor="mm",fill=fg)
    canvas.save(dest)


if __name__ == "__main__":
    # Only the app assets need rebuilding by default; preserve the document
    # ICOs byte-for-byte unless the developer specifically requests them.
    if "--taskbar-only" in argv:
        taskbar_svg()
        with TemporaryDirectory() as directory:
            group("lumiv-taskbar", raster("lumiv-taskbar", Path(directory)))
        raise SystemExit
    mark_svg()
    taskbar_svg()
    args = [arg for arg in argv[1:] if arg != "--all"]
    with TemporaryDirectory() as directory:
        temp = Path(directory)
        files = [raster(stem,temp) if "--all" in argv else current_group(stem)
                 for stem in STEMS[:2]]
        exterior = raster("lumiv",temp)
        mark = raster("lumiv-mark",temp)
        taskbar = raster("lumiv-taskbar",temp)
    if "--all" in argv:
        for stem, icons in zip(STEMS[:2],files):
            group(stem,icons)
    group("lumiv",exterior)
    group("lumiv-mark",mark)
    group("lumiv-taskbar",taskbar)
    mark[256].save(ASSETS/"lumiv-mark.png", format="PNG", optimize=True)
    if args:
        preview(files+[exterior,mark],args[0])
