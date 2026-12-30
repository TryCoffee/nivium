// Lets the user hide parts of the page for good: they point at one, which is marked, and click. It runs only once they have asked
// for that. Nothing of the page's is clicked by that. All a page could meddle with is how its own boxes are named, and the
// browser takes no more than such names (`parts.rs`). `style` replaces the style sheet that hides, where the engine has a way
// of its own.
(send, style) => {
  const root = document.documentElement;
  const sheet = style ? null : new CSSStyleSheet();
  // Each choice as a list of all that is hidden by then, the newest last.
  const choices = [[]];
  const now = () => choices.at(-1);
  let layer = null, box = null, at = null, aim = null, due = 0;

  // Names that will be the same the next time: no numbers made up for the occasion, nor how the box just happens to be.
  const NAME = /^-?[A-Za-z_][\w-]*$/;
  const STATE = /^(?:is|has|js|no)-|^(?:active|open(?:ed)?|closed?|show[ns]?|visible|hidden|hover(?:ed)?|focus(?:ed)?|selected|current|loaded|loading|lazy\w*|sticky|stuck|animated?|fade|in|out|first|last|odd|even)$/i;
  const lasts = (name) => {
    const numbers = name.match(/\d+/g) ?? [];
    return NAME.test(name) && name.length < 64 && numbers.length < 3 && (numbers.every((n) => n.length < 3) || /\d+x\d+/.test(name));
  };
  // Names for how a box looks: another page may have many of them, even if this one has not.
  const COMMON = /^(?:row|col|container|wrap(?:per)?|inner|outer|content|main|box|block|section|item|card|grid|flex|group|list|text|image|widget|module|panel|clearfix)$|^(?!ads?-)[a-z]{1,4}(?:-[a-z]+)*-\d+$/;
  const only = (selector, e) => {
    const found = document.querySelectorAll(selector);
    return found.length === 1 && found[0] === e;
  };
  // A selector for this element alone: from the nearest box around it (or itself) that has a name nothing else has.
  const naming = (e) => {
    const steps = [];
    for (; e && e !== root; e = e.parentElement) {
      // What it is called differs from page to page.
      if (e === document.body) {
        steps.unshift("body");
        break;
      }
      const tag = /^[a-z][a-z0-9-]*$/.test(e.localName) ? e.localName : "*";
      // Not `e.id`: a form's fields can stand in for that.
      const id = e.getAttribute("id") ?? "";
      const classes = [...e.classList].filter((c) => NAME.test(c) && c.length < 64 && !STATE.test(c));
      const good = classes.filter(lasts);
      const own = (lasts(id) && only(`#${id}`, e) && `#${id}`) || good.filter((c) => !COMMON.test(c)).map((c) => `.${c}`).find((c) => only(c, e));
      if (own) {
        steps.unshift(tag + own);
        break;
      }
      let step = tag + (good.length ? good : classes).slice(0, 3).map((c) => `.${c}`).join("");
      const beside = [...(e.parentElement?.children ?? [])];
      if (beside.filter((b) => b.matches(step)).length > 1) step += `:nth-of-type(${1 + beside.filter((b) => b.localName === e.localName).indexOf(e)})`;
      steps.unshift(step);
    }
    return steps.join(" > ");
  };

  const whole = (e) => !e || e === root || e === document.body;
  // What the user means by a point in the page: also the boxes that hold nothing but that.
  const meant = (e) => {
    while (e?.ownerSVGElement) e = e.ownerSVGElement;
    if (whole(e)) return null;
    for (let p; !whole((p = e.parentElement)); e = p) {
      const a = e.getBoundingClientRect(), b = p.getBoundingClientRect();
      if (Math.abs(a.left - b.left) + Math.abs(a.top - b.top) + Math.abs(a.right - b.right) + Math.abs(a.bottom - b.bottom) > 4) break;
    }
    return e;
  };
  const under = (x, y) => document.elementsFromPoint(x, y).find((e) => e !== layer);
  // The next box around it that is still to be seen.
  const around = (e) => {
    for (e = e.parentElement; !whole(e); e = e.parentElement) {
      const { width, height } = e.getBoundingClientRect();
      if (width && height) return e;
    }
    return null;
  };

  // Behind something that covers the page, it often cannot scroll. That is over, too, once the thing is gone.
  const above = (e) => {
    for (; e; e = e.parentElement) if (getComputedStyle(e).position === "fixed") return true;
    return false;
  };
  const stuck = () => {
    const long = Math.max(root.scrollHeight, document.body?.scrollHeight ?? 0) > innerHeight + 10;
    return long && [root, document.body].some((e) => e && /hidden|clip/.test(getComputedStyle(e).overflowY));
  };
  const frees = () => now().some((p) => p.frees);

  const free = "html:not(#a#b){overflow-y:auto!important}\nbody:not(#a#b){overflow:visible!important}";
  const css = () => now().map(({ selector }) => `${selector}:not(#a#b){display:none!important;position:absolute!important;clip-path:inset(100%)!important;pointer-events:none!important}`).concat(frees() ? free : []).join("\n");
  const changed = () => {
    if (style) style(css());
    else {
      sheet.replaceSync(css());
      if (!document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    }
    const last = now().at(-1);
    send(JSON.stringify({ parts: now().map((p) => p.selector).concat(frees() ? "body" : []), wider: !!last && !!around(last.e) }));
    look();
  };
  const hide = (e, before, freed) => {
    if (!e) return;
    // While a dialog is open, nothing else on the page works, even if it cannot be seen.
    const modal = e.matches("dialog:modal"), part = { e, modal, selector: naming(e), frees: freed || ((modal || above(e)) && stuck()) };
    choices.push([...before, part]);
    if (modal) e.close();
    changed();
  };
  const back = () => {
    const [last, before] = [choices.pop().at(-1), now()];
    if (last.modal && !before.includes(last) && last.e.isConnected) try { last.e.showModal(); } catch {}
    changed();
  };

  const mark = () => {
    due = 0;
    if (!layer) return;
    put();
    aim = at && meant(under(...at));
    const { left, top, width, height } = aim?.getBoundingClientRect() ?? {};
    box.style.display = aim ? "block" : "none";
    if (aim) Object.assign(box.style, { left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` });
  };
  // Above all else; in a dialog, if one is open.
  const put = () => {
    const home = [...document.querySelectorAll("dialog:modal")].at(-1) ?? root;
    if (layer.parentNode === home) return;
    home.append(layer);
    try { layer.showPopover(); } catch {}
  };
  const look = () => { due ||= requestAnimationFrame(mark); };

  // The layer lies over the page, so all the mouse does is about it, not about the page.
  const scroll = (e, x, y) => {
    for (; e && e !== root; e = e.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(e), left = e.scrollLeft, top = e.scrollTop;
      e.scrollBy({ left: /auto|scroll/.test(overflowX) ? x : 0, top: /auto|scroll/.test(overflowY) ? y : 0, behavior: "instant" });
      if (e.scrollLeft !== left || e.scrollTop !== top) return true;
    }
    return false;
  };
  const mouse = (event) => {
    if (!event.isTrusted || event.target !== layer) return;
    event.stopImmediatePropagation();
    if (event.type === "wheel") {
      const unit = event.deltaMode ? 24 : 1;
      if (!event.ctrlKey && scroll(under(event.clientX, event.clientY), event.deltaX * unit, event.deltaY * unit)) event.preventDefault();
      return;
    }
    event.preventDefault();
    at = [event.clientX, event.clientY];
    if (event.type === "click" && event.button === 0) {
      mark();
      hide(aim, now());
    } else look();
  };
  const key = (event) => {
    if (!event.isTrusted || event.key !== "Escape") return;
    event.stopImmediatePropagation();
    event.preventDefault();
    over();
  };
  const MOUSE = ["pointerdown", "pointerup", "pointermove", "mousedown", "mouseup", "mousemove", "click", "auxclick", "dblclick", "contextmenu"];
  const listen = (change) => {
    for (const type of MOUSE) window[change](type, mouse, true);
    window[change]("wheel", mouse, { capture: true, passive: false });
    window[change]("keydown", key, true);
    window[change]("scroll", look, true);
    window[change]("pagehide", over, true);
  };
  const begin = () => {
    if (layer) return;
    layer = document.createElement("div");
    box = document.createElement("div");
    const looks = { all: "initial", display: "block", position: "fixed", inset: "0", width: "100vw", height: "100vh", overflow: "hidden", cursor: "crosshair", "z-index": "2147483647" };
    for (const name in looks) layer.style.setProperty(name, looks[name], "important");
    Object.assign(box.style, { display: "none", position: "absolute", boxSizing: "border-box", background: "rgb(47 128 237 / .28)", border: "2px solid rgb(47 128 237)", borderRadius: "4px", boxShadow: "0 0 0 1px rgb(255 255 255 / .7)", pointerEvents: "none" });
    layer.attachShadow({ mode: "closed" }).append(box);
    layer.popover = "manual";
    put();
    listen("addEventListener");
  };
  const end = () => {
    if (!layer) return;
    listen("removeEventListener");
    layer.remove();
    layer = box = at = aim = null;
  };
  const over = () => {
    end();
    send("");
  };

  // What the user wants (`engine::Hide`); `x`, `y`: at this place on the page.
  return (step, x, y) => {
    if (step === "done") return end();
    if (step === "back" && choices.length > 1) back();
    const last = now().at(-1);
    if (step === "wider" && last) hide(around(last.e), now().slice(0, -1), last.frees);
    if (step === "choose" || step === "at") begin();
    if (step === "at") hide(meant(under(x, y)), now());
  };
}
