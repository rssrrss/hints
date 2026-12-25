const blockOf = el => { while (el.parentElement) { const d = getComputedStyle(el).display;
  if (d.startsWith("inline") || d === "contents" || d === "ruby") el = el.parentElement; else break; } return el; };
const map = new Map();
for (const [n, p, r] of texts()) { const b = blockOf(p); let e = map.get(b); if (!e) map.set(b, e = {rects: [], text: []});
  for (const q of r.getClientRects()) e.rects.push(q); e.text.push(n.data); }
const items = [];
for (const [b, e] of map) {
  const pre = getComputedStyle(b).whiteSpace.startsWith("pre");
  const text = pre ? e.text.join("").trim() : e.text.join("").replace(/\s+/g, " ").trim();
  if (text.replace(/[^\p{L}\p{N}]/gu, "").length < 2) continue;
  let l = 1e9, t = 1e9, rr = -1e9, bb = -1e9;
  for (const q of e.rects) { l = Math.min(l, q.left); t = Math.min(t, q.top); rr = Math.max(rr, q.right); bb = Math.max(bb, q.bottom); }
  const c = clip({left: l, top: t, right: rr, bottom: bb}); if (!c) continue;
  const q0 = e.rects[0]; if (!shown(b, Math.min(Math.max(q0.left + 2, 0), W - 1), Math.min(Math.max(q0.top + q0.height / 2, 0), H - 1))) continue;
  items.push([...c, text]);
}
return {vis, focus, w: W, h: H, items};
