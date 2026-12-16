"""Rasterize the original Lumiv dashboard vector to a small opaque WIC texture."""
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from PIL import Image

assets=Path(__file__).resolve().parent
with TemporaryDirectory() as directory:
    path=Path(directory)/"background.png"
    run(["inkscape",str(assets/"lumiv-home.svg"),"--export-width=1152",
         f"--export-filename={path}"],check=True)
    with Image.open(path) as image:
        image.convert("RGB").save(assets/"lumiv-home.jpg",quality=97,subsampling=0,optimize=True)
