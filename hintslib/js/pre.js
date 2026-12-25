const vis = document.visibilityState, focus = document.hasFocus();
if (vis !== "visible") return {vis, focus};
const W = innerWidth, H = innerHeight;
const clip = r => { const x0 = Math.max(r.left, 0), y0 = Math.max(r.top, 0), x1 = Math.min(r.right, W), y1 = Math.min(r.bottom, H);
  return x1 - x0 < 3 || y1 - y0 < 3 ? null : [x0, y0, x1 - x0, y1 - y0]; };
const SKIP = /^(SCRIPT|STYLE|NOSCRIPT|TEXTAREA|TEMPLATE)$/;
const roots = () => { const rs = [document.body]; for (let i = 0; i < rs.length; i++) for (const e of rs[i].querySelectorAll("*")) if (e.shadowRoot) rs.push(e.shadowRoot); return rs; };
const texts = () => { const out = []; for (const root of roots()) { const tw = document.createTreeWalker(root, NodeFilter.SHOW_TEXT); let n;
  while ((n = tw.nextNode())) { const p = n.parentElement; if (!p || SKIP.test(p.tagName) || !n.data.trim()) continue;
    const cs = getComputedStyle(p); if (cs.visibility === "hidden" || cs.display === "none") continue;
    let sr = false; for (let q = p, d = 0; q && q !== document.body && d < 6; q = q.parentElement, d++) {
      if (getComputedStyle(q).overflow !== "visible") { const b = q.getBoundingClientRect(); if (b.width < 4 || b.height < 4) { sr = true; break; } } }
    if (sr) continue;
    const r = document.createRange(); r.selectNodeContents(n);
    if (!clip(r.getBoundingClientRect())) continue; out.push([n, p, r]); } } return out; };
const rel = (p, e) => { if (e === p || p.contains(e) || e.contains(p)) return true;
  for (let q = p; q; q = q.parentElement || q.getRootNode().host) if (q === e) return true; return false; };
const shown = (p, x, y) => { const st = document.elementsFromPoint(x, y); const i = st.findIndex(e => rel(p, e)); if (i < 0) return false;
  for (let k = 0; k < i; k++) { const e = st[k], cs = getComputedStyle(e);
    if (/^(IMG|VIDEO|CANVAS|IFRAME|SVG)$/i.test(e.tagName) || cs.backgroundImage !== "none" || !/^rgba?\(.*,\s*0(\.\d+)?\)$|^transparent$/.test(cs.backgroundColor)) return false; }
  return true; };
