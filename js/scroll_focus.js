(() => { const e = window.__hs[{{i}}]; if (!e) return 0;
if (e === document.scrollingElement) { if (document.activeElement && document.activeElement.blur) document.activeElement.blur(); return 1; }
if (!e.hasAttribute("tabindex")) e.tabIndex = -1;
e.focus({preventScroll: true}); return 1; })()
