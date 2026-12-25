#!/usr/bin/env python3
"""Builds apps/docscrab/web/share.css (the public share page) from the parts of web-shared/app.css it needs.
Run after changing the colour tokens, the rendered-markdown styles or the v1 block styles."""
import pathlib, re

root = pathlib.Path(__file__).resolve().parent.parent
css = (root / "web-shared/app.css").read_text()
fonts = css[css.index("@font-face") : css.index(":root {")]
tokens = css[css.index(":root {") : css.index("/* ", css.index(":root.dark"))]
i = css.index("/* Rendered markdown */")
md = css[i : css.index("\n/*", i + 10)]
v1 = css[css.index("/* ================================================================ v1.0") :]
keep = [p for p in re.split(r"(?=/\* -{10,})", v1)
        if p.startswith("/* =====") or any(k in p for k in ("smart tables", "charts, frames", "Popups of the blocks"))]
page = """
* { box-sizing: border-box; }
html, body { margin: 0; background: var(--surface); color: var(--on-surface); font-family: var(--font); }
main { max-width: 760px; margin: 0 auto; padding: 48px 24px 96px; }
.doc-title { font-size: 36px; font-weight: 450; margin: 0 0 24px; line-height: 1.2; }
footer { text-align: center; color: var(--outline); font-size: 12px; padding: 24px; }
a.plain { color: inherit; border: 0; cursor: default; }
.markdown a.tag.plain { color: var(--on-tertiary-container); }
.smart-filter { display: none; }
@media print { footer { display: none; } main { padding: 0; } }
"""
(root / "apps/docscrab/web/share.css").write_text(
    "/* Public share page — generated from app.css by web-src/share_css.py; don't edit by hand. */\n"
    + fonts + tokens + "\n" + md + "\n" + "".join(keep) + page
)
