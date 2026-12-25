const els = [], items = [], main = document.scrollingElement;
if (main && main.scrollHeight > H + 4) { els.push(main); items.push([0, 0, W, H]); }
for (const root of roots()) for (const e of root.querySelectorAll("*")) {
  if (e === main || e === document.body || e === document.documentElement) continue;
  const cs = getComputedStyle(e);
  if (!/(auto|scroll|overlay)/.test(cs.overflowY) || e.scrollHeight <= e.clientHeight + 4 || e.clientHeight < 40) continue;
  const c = clip(e.getBoundingClientRect()); if (!c || !shown(e, c[0] + c[2] / 2, c[1] + c[3] / 2)) continue;
  els.push(e); items.push(c);
}
window.__hs = els;
return {vis, focus, w: W, h: H, items};
