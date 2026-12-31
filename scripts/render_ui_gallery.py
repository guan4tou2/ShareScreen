"""Build one offline index.html that puts UI snapshots side by side (docs/UI_GUIDELINES.md 10).

Usage: python3 scripts/render_ui_gallery.py <folder> [--before <folder>]

<folder> holds mac-<theme>-<page>.png from UISnapshotTests and, if present, windows-*.png
from scripts/capture_windows_ui.ps1. Each row is one page: dark and light Mac, then the
Windows captures of that page, then the same page from --before when given. The page needs
no server; open index.html directly. Keep the images and the page out of the repository.
"""
import html
import os
import sys
from pathlib import Path

args = sys.argv[1:]
if not args:
    sys.exit(__doc__)
folder = Path(args[0]).resolve()
before = Path(args[args.index("--before") + 1]).resolve() if "--before" in args else None
pngs = sorted(p.name for p in folder.glob("*.png"))
pages = sorted({name.split("-", 2)[2][:-4] for name in pngs if name.startswith("mac-") and name.count("-") >= 2})


def cell(path: Path, label: str) -> str:
    src = html.escape(os.path.relpath(path, folder))
    return (f'<figure><a href="{src}"><img src="{src}" alt="{html.escape(label)}" loading="lazy"></a>'
            f"<figcaption>{html.escape(label)}</figcaption></figure>")


rows = []
for page in pages:
    cells = [cell(folder / f"mac-{theme}-{page}.png", f"Mac {theme}") for theme in ("dark", "light")
             if (folder / f"mac-{theme}-{page}.png").exists()]
    cells += [cell(folder / name, name[:-4]) for name in pngs
              if name.startswith(f"windows-{page}") or (page == "displays" and name.startswith("windows-displays"))]
    if before:
        cells += [cell(before / f"mac-{theme}-{page}.png", f"改版前 Mac {theme}") for theme in ("dark", "light")
                  if (before / f"mac-{theme}-{page}.png").exists()]
    rows.append(f'<section><h2>{html.escape(page)}</h2><div class="row">{"".join(cells)}</div></section>')
style = """
body{margin:24px;font:14px -apple-system,"Segoe UI",sans-serif;background:#14171F;color:#F5F6F8}
h1{font-size:24px;margin:0 0 16px}h2{font-size:14px;margin:24px 0 8px;color:#A2A6B4}
.row{display:flex;gap:12px;overflow-x:auto;align-items:flex-start}
figure{margin:0;flex:0 0 auto}img{width:420px;border:1px solid #3D465E;border-radius:8px;display:block}
figcaption{font-size:12px;color:#A2A6B4;margin-top:4px}
label{font-size:12px;color:#A2A6B4}input{vertical-align:middle}
body.big img{width:860px}
"""
page = f"""<!DOCTYPE html><html lang="zh-Hant"><head><meta charset="utf-8"><title>ShareScreen 介面對照</title>
<style>{style}</style></head><body><h1>ShareScreen 介面對照</h1>
<label><input type="checkbox" onchange="document.body.classList.toggle('big',this.checked)"> 放大</label>
{"".join(rows) or "<p>這個資料夾沒有 mac-*.png。</p>"}</body></html>
"""
(folder / "index.html").write_text(page)
print(folder / "index.html")
