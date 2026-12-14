// Runs in every page before its own scripts, but does nothing until the browser answers that ads are
// blocked here. Then it reports class names and ids as they appear, and gets CSS for those that ads
// use. A function of its own: pages find no trace of it but the style sheet (a constructed one, so
// that a page's content policy does not apply).
//
// It must not slow busy pages down: the first change ends the listening, and one look at the whole
// page, once it is idle, replaces looking at every change. The larger the page, the rarer the looks.
(send) => {
  const sheet = new CSSStyleSheet();
  const texts = new Set(), classes = new Set(), ids = new Set();
  const wait = setTimeout, idle = requestIdleCallback, now = performance.now.bind(performance);
  let pause = 0, watching = false;

  const look = () => {
    const start = now();
    const newClasses = [], newIds = [];
    for (const e of document.querySelectorAll("[class],[id]")) {
      const text = e.getAttribute("class"), id = e.getAttribute("id");
      if (text && !texts.has(text)) {
        texts.add(text);
        for (const c of e.classList) if (!classes.has(c)) classes.add(c), newClasses.push(c);
      }
      if (id && !ids.has(id)) ids.add(id), newIds.push(id);
    }
    if (newClasses.length || newIds.length) send(newClasses.join(" "), newIds.join("\n"));
    // At most about 2 % of the page's time.
    pause = Math.max(50, 50 * (now() - start));
    listen();
  };
  const changes = new MutationObserver(() => {
    changes.disconnect();
    wait(() => idle(look, { timeout: 200 }), pause);
  });
  const listen = () =>
    changes.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "id"] });

  // `watch`: the general rules apply here, not only those for the site.
  return (css, watch) => {
    if (sheet.cssRules.length) {
      for (const rule of css.split("\n")) try { sheet.insertRule(rule); } catch {}
    } else {
      sheet.replaceSync(css);
    }
    if (css && !document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    if (watch && !watching) {
      watching = true;
      look();
    }
  };
}
