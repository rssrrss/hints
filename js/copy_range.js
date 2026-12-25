(() => { const w = window.__hw, a = w[{{a}}], b = w[{{b}}]; if (!a || !b) return "";
const r = document.createRange(); r.setStart(a[0], a[1]); r.setEnd(b[0], b[2]);
const s = getSelection(); s.removeAllRanges(); s.addRange(r); const t = s.toString(); s.removeAllRanges(); return t; })()
