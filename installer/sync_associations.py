"""Sync the installer-owned associations to the app's supported extensions."""
from pathlib import Path
import re
from sys import argv

here=Path(__file__).resolve().parent
model=(here.parent/"src/model.rs").read_text(encoding="utf-8")
out = ["; Generated from PHOTO_EXTS and MOVIE_EXTS in src/model.rs.", ""]
for mode in ["Photo","Movie"]:
    m=re.search(r"pub const "+mode.upper()+r"_EXTS:[^=]+=\s*&\[(.*?)\];",model,re.S)
    assert m,mode
    suffixes=re.findall(r'"(\.[a-z0-9]+)"',m[1])
    assert len(suffixes) >= 7 and len(suffixes)==len(set(suffixes))
    out.append(f'!macro {mode}Extensions operation progid')
    out.extend(f'  !insertmacro ${{operation}} "{ext}" "${{progid}}"' for ext in suffixes)
    out += ['!macroend','']
text="\n".join(out)+"\n"
path=here/"Associations.nsh"
if "--check" in argv:
    assert path.read_text()==text, "Run sync_associations.py before building Setup"
else:
    path.write_text(text,encoding="utf-8")
