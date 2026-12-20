// Public share page: hydrates the rendered note (tables, charts, embeds, math) read-only.
import { ICONS } from "/icons.js";
import { hydrate, setIconRenderer } from "/blocks.js";

const icon = (n) => (ICONS[n] ? `<svg viewBox="0 -960 960 960" aria-hidden="true"><path d="${ICONS[n]}"/></svg>` : "");
setIconRenderer(icon);
if (matchMedia("(prefers-color-scheme: dark)").matches) document.documentElement.classList.add("dark");
const main = document.querySelector("main");
hydrate(main, { dateHref: () => "#" });
// Links to other notes of the vault lead nowhere for a visitor.
main.querySelectorAll("a[data-href], a.wikilink, a.tag").forEach((a) => { a.removeAttribute("href"); a.classList.add("plain"); });
const math = main.querySelectorAll(".math-inline, .math-display");
if (math.length) {
  const s = document.createElement("script");
  s.src = "/vendor/katex/katex.min.js";
  s.onload = () => math.forEach((el) => { try { window.katex.render(el.textContent, el, { displayMode: el.classList.contains("math-display"), throwOnError: false }); } catch {} });
  document.head.append(s);
}
