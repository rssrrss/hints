const words = [], items = [];
for (const [n, p] of texts()) { const re = /\S+/g; let m;
  while ((m = re.exec(n.data)) && words.length < 4000) {
    const r = document.createRange(); r.setStart(n, m.index); r.setEnd(n, m.index + m[0].length);
    const c = clip(r.getBoundingClientRect()); if (!c || !shown(p, c[0] + c[2] / 2, c[1] + c[3] / 2)) continue;
    words.push([n, m.index, m.index + m[0].length]); items.push(c); } }
window.__hw = words;
return {vis, focus, w: W, h: H, items};
