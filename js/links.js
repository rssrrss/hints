const sel = 'a[href],button,input:not([type=hidden]),select,textarea,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[onclick],[contenteditable=""],[contenteditable=true],[tabindex]:not([tabindex="-1"])';
const items = [];
for (const el of document.querySelectorAll(sel)) {
  const c = clip(el.getBoundingClientRect()); if (!c) continue;
  if (!shown(el, c[0] + c[2] / 2, c[1] + c[3] / 2)) continue;
  const cs = getComputedStyle(el); if (cs.visibility === "hidden" || cs.pointerEvents === "none") continue;
  items.push(c);
}
return {vis, focus, w: W, h: H, items};
