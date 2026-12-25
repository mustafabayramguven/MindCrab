#!/usr/bin/env python3
"""Adds every Material Symbols (Rounded, weight 400) icon the web UI names to web-shared/icons.js.

Usage: npm pack @material-symbols/svg-400 && tar xzf material-symbols-svg-400-*.tgz
       python3 web-src/icons.py path/to/package/rounded
"""
import json, re, sys, pathlib

root = pathlib.Path(__file__).resolve().parent.parent
src = pathlib.Path(sys.argv[1])
js = (root / "web-shared/icons.js").read_text()
head, body = js[: js.index("{")], js[js.index("{") : js.rindex("}") + 1]
icons = json.loads(body)
files = [*root.glob("web-shared/*.js"), *root.glob("apps/*/web/*.js"), *root.glob("apps/*/web/index.html")]
text = "".join(p.read_text() for p in files)
names = set(re.findall(r'data-icon="([a-z0-9_]+)"', text))
names |= set(re.findall(r'\bI\(\s*"([a-z0-9_]+)"', text))
names |= set(re.findall(r'\bicon:\s*"([a-z0-9_]+)"', text))
# Icon maps (TYPE_ICONS, CALLOUT_ICONS, …): `const X_ICONS = { key: "icon", … }`.
for m in re.finditer(r"_ICONS = \{([^}]*)\}", text):
    names |= set(re.findall(r':\s*"([a-z0-9_]+)"', m.group(1)))
names |= set(re.findall(r'\bB\("[a-z0-9]+",\s*"([a-z0-9_]+)"', text))
# Icons picked by a ternary: I(cond ? "a" : "b").
names |= set(re.findall(r'I\([^)]*?\?\s*"([a-z0-9_]+)"\s*:\s*"[a-z0-9_]+"', text))
names |= set(re.findall(r'I\([^)]*?\?\s*"[a-z0-9_]+"\s*:\s*"([a-z0-9_]+)"', text))
added = []
for n in sorted(names):
    if n in icons:
        continue
    f = src / f"{n}.svg"
    if not f.exists():
        continue
    d = re.search(r' d="([^"]+)"', f.read_text())
    if d:
        icons[n] = d.group(1)
        added.append(n)
(root / "web-shared/icons.js").write_text(head + json.dumps(icons, separators=(",", ":")) + ";\n")
print(len(added), "added:", " ".join(added))
