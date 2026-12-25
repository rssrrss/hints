(() => { const els = window.__hs, e = els[{{i}}]; if (!e) return null;
const set = new Set(els), main = document.scrollingElement;
const r = e === main ? {left: 0, top: 0, right: innerWidth, bottom: innerHeight} : e.getBoundingClientRect();
const L = Math.max(r.left, 0), T = Math.max(r.top, 0), R = Math.min(r.right, innerWidth), B = Math.min(r.bottom, innerHeight);
const bad = "a,button,input,select,textarea,summary,label,video,audio,iframe,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[onclick],[contenteditable]";
for (let i = 1; i < 10; i++) for (let j = 1; j < 10; j++) {
  const x = L + (R - L) * i / 10, y = T + (B - T) * j / 10, el = document.elementFromPoint(x, y);
  if (!el || el.closest(bad) || getComputedStyle(el).cursor === "pointer") continue;
  let n = el; while (n && !set.has(n)) n = n.parentElement || n.getRootNode().host;
  if (n === e) return [x, y];
}
return null; })()
