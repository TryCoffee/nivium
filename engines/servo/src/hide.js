// Run in the page a few times after it loads (view.rs): hides the boxes of blocked ads. `selectors`: all
// so far. Returns the class names and ids there are, for the browser to find more.
((selectors) => {
  const hidden = "{display:none!important}";
  const documents = [document], classes = new Set(), ids = new Set();
  for (const d of documents) {
    for (const frame of d.querySelectorAll("iframe")) {
      // Those of other sites cannot be reached.
      try { if (frame.contentDocument) documents.push(frame.contentDocument); } catch {}
    }
    if (selectors.length && d.documentElement) {
      let style = d.querySelector("style[data-hide]");
      if (!style) {
        style = d.createElement("style");
        style.dataset.hide = "";
        d.documentElement.append(style);
      }
      // One by one: a selector that Servo does not know must not spoil the others.
      const sheet = style.sheet;
      while (sheet && sheet.cssRules.length < selectors.length) {
        const next = sheet.cssRules.length;
        try { sheet.insertRule(selectors[next] + hidden, next); } catch { sheet.insertRule("hide" + hidden, next); }
      }
      // The page's content policy forbids style sheets.
      if (!sheet)
        for (const s of selectors)
          try { for (const e of d.querySelectorAll(s)) e.style.setProperty("display", "none", "important"); } catch {}
    }
    for (const e of d.querySelectorAll("[class],[id]")) {
      for (const c of e.classList) classes.add(c);
      if (e.id) ids.add(e.id);
    }
  }
  return [...classes].join(" ") + "\n" + [...ids].join("\n");
})
