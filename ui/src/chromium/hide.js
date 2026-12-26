// Runs in every page before its own scripts, but does nothing until the browser answers that ads are
// blocked here. Then it reports class names and ids as they appear, and gets CSS for those that ads
// use. A function of its own: pages find no trace of it but the style sheet (a constructed one, so
// that a page's content policy does not apply). `style` adds CSS in another way, where the engine has one.
//
// It must not slow busy pages down: the first change ends the listening, and one look at the whole
// page, once it is idle, replaces looking at every change. The larger the page, the rarer the looks.
(send, style) => {
  const sheet = style ? null : new CSSStyleSheet();
  const texts = new Set(), classes = new Set(), ids = new Set();
  const wait = setTimeout, idle = requestIdleCallback, now = performance.now.bind(performance);
  let pause = 0, watching = false, rules = [];

  // Rules that CSS cannot express: "a box with this text", "two boxes further out". Each is a list of steps
  // from elements to elements, and what to do with those that are left (nothing said: hide them).
  const test = (wanted) => {
    const [, pattern, flags] = /^\/(.+)\/([a-z]*)$/s.exec(wanted) ?? [];
    if (pattern === undefined) return (text) => text.includes(wanted);
    const regex = new RegExp(pattern, flags.replace("g", ""));
    return (text) => regex.test(text);
  };
  const styled = (arg, pseudo) => {
    const at = arg.indexOf(":"), name = arg.slice(0, at).trim(), fits = test(arg.slice(at + 1).trim());
    const whole = /^\s*\//.test(arg.slice(at + 1));
    return (e) => {
      const value = getComputedStyle(e, pseudo).getPropertyValue(name);
      return whole ? fits(value) : value === arg.slice(at + 1).trim();
    };
  };
  const below = (e, selector) => {
    if (/^\s*[+~]/.test(selector)) {
      const n = 1 + [...(e.parentElement?.children ?? [])].indexOf(e);
      return n ? [...e.parentElement.querySelectorAll(`:scope > :nth-child(${n})${selector}`)] : [];
    }
    if (/^\s/.test(selector) || selector.startsWith(">")) return [...e.querySelectorAll(`:scope${selector}`)];
    return e.matches(selector) ? [e] : [];
  };
  const each = (f) => (arg) => { const g = f(arg); return (list) => list.filter(g); };
  const steps = {
    "css-selector": (arg) => (list) => list ? list.flatMap((e) => below(e, arg)) : [...document.querySelectorAll(arg)],
    "has-text": each((arg) => { const fits = test(arg); return (e) => fits(e.textContent); }),
    "min-text-length": each((arg) => (e) => e.textContent.length >= +arg),
    "matches-css": each((arg) => styled(arg, null)),
    "matches-css-before": each((arg) => styled(arg, "::before")),
    "matches-css-after": each((arg) => styled(arg, "::after")),
    "matches-attr": each((arg) => {
      const [name, value] = (arg.match(/"(?:[^"\\]|\\.)*"|[^=]+/g) ?? []).map((p) => p.replace(/^"|"$/g, ""));
      const named = name.startsWith("/") ? test(name) : (n) => n === name, fits = value === undefined ? () => true : test(value);
      return (e) => [...e.attributes].some((a) => named(a.name) && fits(a.value));
    }),
    "matches-path": (arg) => { const fits = test(arg); return (list) => fits(location.pathname + location.search) ? list ?? [document.documentElement] : []; },
    upward: (arg) => (list) => list.map((e) => {
      if (!/^\d+$/.test(arg)) return e.parentElement?.closest(arg);
      for (let n = +arg; n-- && e;) e = e.parentElement;
      return e;
    }).filter(Boolean),
    xpath: (arg) => (list) => (list ?? [document]).flatMap((e) => {
      const found = document.evaluate(arg, e, null, 7, null);
      return Array.from({ length: found.snapshotLength }, (_, i) => found.snapshotItem(i)).filter((n) => n.nodeType === 1);
    }),
  };
  const understand = (rule) => {
    const { selector, action } = JSON.parse(rule);
    // What a page shows first may later show something else: hidden boxes come back if a rule no longer fits.
    return { run: selector.map(({ type, arg }) => steps[type](arg)), action, hidden: new Set() };
  };
  const apply = (rule) => {
    const found = new Set(rule.run.reduce((list, step) => step(list), undefined));
    const { type, arg } = rule.action ?? {};
    if (!type) {
      for (const e of rule.hidden) if (!found.has(e)) e.style.removeProperty("display"), rule.hidden.delete(e);
      for (const e of found) e.style.setProperty("display", "none", "important"), rule.hidden.add(e);
    } else for (const e of found) {
      if (type === "remove") e.remove();
      else if (type === "style") for (const part of arg.split(";")) {
        const at = part.indexOf(":");
        if (at > 0) e.style.setProperty(part.slice(0, at).trim(), part.slice(at + 1).replace(/!\s*important\s*$/, "").trim(), "important");
      }
      else if (type === "remove-attr") e.removeAttribute(arg);
      else if (type === "remove-class") e.classList.remove(arg);
    }
  };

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
    for (const rule of rules) try { apply(rule); } catch {}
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
    changes.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "id"], characterData: rules.length > 0 });

  // `watch`: the general rules apply here, not only those for the site.
  return (css, watch, special) => {
    if (special) rules = JSON.parse(special).flatMap((rule) => { try { return [understand(rule)]; } catch { return []; } });
    if (style) {
      if (css) style(css);
    } else if (sheet.cssRules.length) {
      for (const rule of css.split("\n")) try { sheet.insertRule(rule); } catch {}
    } else {
      sheet.replaceSync(css);
    }
    if (sheet && css && !document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    if ((watch || rules.length) && !watching) {
      watching = true;
      look();
    }
  };
}
