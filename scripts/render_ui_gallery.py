"""Build an offline index.html that puts UI snapshots side by side (docs/UI_GUIDELINES.md §10).

Usage: python3 scripts/render_ui_gallery.py <folder> [--before <folder>]

<folder> holds mac-<theme>-<page>.png from UISnapshotTests and, if present, windows-*.png
from scripts/capture_windows_ui.ps1. Each section shows the dark Mac state (and light ones from older baselines), matching
Windows captures, and --before baselines when given. Open index.html directly; no server
is needed. Keep generated images and index.html out of the repository.
"""
import html
import os
import sys
from pathlib import Path

STATE_META = {
    "home": ("首頁", "未配對（預設）", 10),
    "home-pairing": ("首頁", "配對中（六格驗證碼）", 11),
    "home-paired": ("首頁", "已配對待連線", 12),
    "home-controlling": ("首頁", "鍵鼠控制中", 13),
    "home-extending": ("首頁", "延伸桌面使用中", 14),
    "home-issue": ("首頁", "異常橫幅提示", 15),
    "displays": ("螢幕", "未連線空狀態", 20),
    "displays-arranged": ("螢幕", "多螢幕排列畫布", 21),
    "settings": ("設定", "精簡總覽（漸進揭露）", 30),
    "settings-diagnostics": ("設定", "診斷與權限展開", 31),
}


def meta_for(page: str) -> tuple[str, str, int]:
    if page in STATE_META:
        return STATE_META[page]
    prefix = page.split("-", 1)[0]
    cat = {"home": "首頁", "displays": "螢幕", "settings": "設定"}.get(prefix, "其他")
    return (cat, page, 99)


def cell(path: Path, label: str, theme: str, folder: Path) -> str:
    src = html.escape(os.path.relpath(path, folder))
    esc_label = html.escape(label)
    return (
        f'<figure class="shot" data-theme="{html.escape(theme)}">'
        f'<button type="button" class="shot-btn" data-src="{src}" data-caption="{esc_label}">'
        f'<img src="{src}" alt="{esc_label}" loading="lazy"></button>'
        f"<figcaption>{esc_label}</figcaption></figure>"
    )


def main() -> None:
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    folder = Path(args[0]).resolve()
    before = Path(args[args.index("--before") + 1]).resolve() if "--before" in args else None
    pngs = sorted(p.name for p in folder.glob("*.png"))
    pages = sorted(
        {name.split("-", 2)[2][:-4] for name in pngs if name.startswith("mac-") and name.count("-") >= 2},
        key=lambda p: (meta_for(p)[2], p),
    )

    rows = []
    for page in pages:
        category, title, _ = meta_for(page)
        cells = []
        for theme, theme_label in (("dark", "Mac 深色"), ("light", "Mac 淺色")):
            p = folder / f"mac-{theme}-{page}.png"
            if p.exists():
                cells.append(cell(p, f"{theme_label} — {title}", theme, folder))
        for name in pngs:
            if name.startswith(f"windows-{page}") or (page == "displays" and name.startswith("windows-displays")):
                cells.append(cell(folder / name, f"Windows — {name[:-4]}", "win", folder))
        if before:
            for theme, theme_label in (("dark", "改版前 Mac 深色"), ("light", "改版前 Mac 淺色")):
                p = before / f"mac-{theme}-{page}.png"
                if p.exists():
                    cells.append(cell(p, f"{theme_label} — {title}", theme, folder))
        rows.append(
            f'<section class="group" data-cat="{html.escape(category)}">'
            f'<div class="group-head"><span class="pill">{html.escape(category)}</span>'
            f'<h2>{html.escape(title)}</h2><code>{html.escape(page)}</code></div>'
            f'<div class="row">{"".join(cells)}</div></section>'
        )

    style = """
:root{color-scheme:dark;--bg:#131719;--panel:#181D20;--card:#1F2529;--well:#283136;--line:#39454B;--ink:#F1F4F6;--muted:#A0ADB3;--accent:#226773;--accent-tint:#1B3238;--accent-ink:#82CDD4}
*{box-sizing:border-box}
body{margin:0;padding:24px 28px 64px;font:14px/1.5 -apple-system,"PingFang TC","Segoe UI",sans-serif;background:var(--bg);color:var(--ink)}
header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:14px;padding-bottom:18px;border-bottom:1px solid var(--line);margin-bottom:20px}
h1{font-size:22px;margin:0;letter-spacing:-.01em}
.sub{color:var(--muted);font-size:13px;margin:2px 0 0}
.controls{display:flex;flex-wrap:wrap;gap:10px;align-items:center}
.seg{display:inline-flex;background:var(--panel);border:1px solid var(--line);border-radius:9px;padding:3px;gap:3px}
.seg button{appearance:none;border:0;background:transparent;color:var(--muted);font:13px/1.2 inherit;padding:6px 12px;border-radius:6px;cursor:pointer}
.seg button:hover{color:var(--ink);background:var(--well)}
.seg button.active{background:var(--accent-tint);color:var(--accent-ink);box-shadow:inset 0 0 0 1px var(--accent)}
.group{margin:0 0 28px}
.group.hidden{display:none}
.group-head{display:flex;align-items:center;gap:10px;margin:0 0 10px}
.group-head h2{font-size:15px;margin:0;font-weight:600}
.group-head code{font:12px ui-monospace,SFMono-Regular,Menlo,monospace;color:var(--muted)}
.pill{font-size:12px;padding:2px 9px;border-radius:999px;background:var(--accent-tint);color:var(--accent-ink)}
.row{display:flex;gap:14px;overflow-x:auto;align-items:flex-start;padding-bottom:4px}
figure.shot{margin:0;flex:0 0 auto}
figure.shot.hidden{display:none}
.shot-btn{display:block;padding:0;border:1px solid var(--line);border-radius:10px;overflow:hidden;background:var(--card);cursor:zoom-in;transition:border-color .15s,transform .15s}
.shot-btn:hover{border-color:var(--accent-ink);transform:translateY(-1px)}
.shot-btn img{width:460px;height:auto;display:block}
body.big .shot-btn img{width:860px}
figcaption{font-size:12px;color:var(--muted);margin-top:6px}
.empty{color:var(--muted);padding:32px 0}
.lightbox{position:fixed;inset:0;background:rgba(10,12,18,.88);display:none;flex-direction:column;align-items:center;justify-content:center;padding:28px;z-index:50}
.lightbox.open{display:flex}
.lightbox img{max-width:94vw;max-height:84vh;border-radius:10px;border:1px solid var(--line);box-shadow:0 20px 60px rgba(0,0,0,.6)}
.lb-bar{display:flex;align-items:center;justify-content:space-between;width:min(960px,94vw);margin-top:12px;color:var(--ink);font-size:13px}
.lb-bar button{background:var(--well);color:var(--ink);border:1px solid var(--line);border-radius:7px;padding:6px 12px;cursor:pointer}
.lb-bar button:hover{border-color:var(--accent-ink)}
"""

    script = """
let activeCat = "全部";
let activeTheme = "all";
const visibleShots = () => Array.from(document.querySelectorAll("figure.shot:not(.hidden) .shot-btn")).filter(b => !b.closest(".group.hidden"));
function applyFilters() {
  document.querySelectorAll(".group").forEach(g => {
    g.classList.toggle("hidden", activeCat !== "全部" && g.dataset.cat !== activeCat);
  });
  document.querySelectorAll("figure.shot").forEach(f => {
    f.classList.toggle("hidden", activeTheme !== "all" && f.dataset.theme !== activeTheme);
  });
}
document.querySelectorAll("[data-filter-cat]").forEach(btn => {
  btn.addEventListener("click", () => {
    activeCat = btn.dataset.filterCat;
    document.querySelectorAll("[data-filter-cat]").forEach(b => b.classList.toggle("active", b === btn));
    applyFilters();
  });
});
document.querySelectorAll("[data-filter-theme]").forEach(btn => {
  btn.addEventListener("click", () => {
    activeTheme = btn.dataset.filterTheme;
    document.querySelectorAll("[data-filter-theme]").forEach(b => b.classList.toggle("active", b === btn));
    applyFilters();
  });
});
document.querySelectorAll("[data-zoom]").forEach(btn => {
  btn.addEventListener("click", () => {
    document.body.classList.toggle("big", btn.dataset.zoom === "big");
    document.querySelectorAll("[data-zoom]").forEach(b => b.classList.toggle("active", b === btn));
  });
});
const lb = document.getElementById("lightbox");
const lbImg = document.getElementById("lb-img");
const lbCap = document.getElementById("lb-cap");
let lbIndex = -1;
function openLightbox(idx) {
  const list = visibleShots();
  if (!list.length) return;
  lbIndex = (idx + list.length) % list.length;
  lbImg.src = list[lbIndex].dataset.src;
  lbCap.textContent = list[lbIndex].dataset.caption + ` (${lbIndex + 1}/${list.length})`;
  lb.classList.add("open");
}
document.addEventListener("click", e => {
  const btn = e.target.closest(".shot-btn");
  if (btn) {
    openLightbox(visibleShots().indexOf(btn));
  } else if (e.target === lb) {
    lb.classList.remove("open");
  }
});
document.getElementById("lb-close").addEventListener("click", () => lb.classList.remove("open"));
document.getElementById("lb-prev").addEventListener("click", () => openLightbox(lbIndex - 1));
document.getElementById("lb-next").addEventListener("click", () => openLightbox(lbIndex + 1));
document.addEventListener("keydown", e => {
  if (!lb.classList.contains("open")) return;
  if (e.key === "Escape") lb.classList.remove("open");
  if (e.key === "ArrowLeft") openLightbox(lbIndex - 1);
  if (e.key === "ArrowRight") openLightbox(lbIndex + 1);
});
"""

    count_text = f"共 {len(pages)} 種畫面狀態、{len(pngs)} 張快照（點擊任一圖片可放大檢視，支援 Esc 與左右鍵切換）"
    doc = f"""<!DOCTYPE html><html lang="zh-Hant"><head><meta charset="utf-8">
<title>ShareScreen 介面狀態對照圖庫</title><style>{style}</style></head><body>
<header>
  <div><h1>ShareScreen 介面狀態對照圖庫</h1><p class="sub">{html.escape(count_text)}</p></div>
  <div class="controls">
    <div class="seg" role="group" aria-label="分頁篩選">
      <button type="button" class="active" data-filter-cat="全部">全部</button>
      <button type="button" data-filter-cat="首頁">首頁</button>
      <button type="button" data-filter-cat="螢幕">螢幕</button>
      <button type="button" data-filter-cat="設定">設定</button>
    </div>
    <div class="seg" role="group" aria-label="主題篩選">
      <button type="button" class="active" data-filter-theme="all">深淺並排</button>
      <button type="button" data-filter-theme="dark">只看深色</button>
      <button type="button" data-filter-theme="light">只看淺色</button>
    </div>
    <div class="seg" role="group" aria-label="縮放比例">
      <button type="button" class="active" data-zoom="normal">標準</button>
      <button type="button" data-zoom="big">放大</button>
    </div>
  </div>
</header>
{"".join(rows) or '<p class="empty">這個資料夾沒有 mac-*.png。</p>'}
<div id="lightbox" class="lightbox" role="dialog" aria-modal="true">
  <img id="lb-img" alt="">
  <div class="lb-bar">
    <span id="lb-cap"></span>
    <div>
      <button type="button" id="lb-prev">上一張</button>
      <button type="button" id="lb-next">下一張</button>
      <button type="button" id="lb-close">關閉（Esc）</button>
    </div>
  </div>
</div>
<script>{script}</script></body></html>
"""
    (folder / "index.html").write_text(doc, encoding="utf-8")
    print(folder / "index.html")


if __name__ == "__main__":
    main()
