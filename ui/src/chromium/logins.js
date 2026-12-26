// Runs in every page before its own scripts: finds login fields, says where they are when one has the
// keyboard, says what a login form sends, and fills a login the user picked in the browser. It hears
// nothing of the saved logins until then. Its own references to what it uses, taken before the page
// can change them. `ratio`: how many pixels a CSS pixel has, for engines that tell pages something else.
(send, ratio = () => window.devicePixelRatio) => {
  const doc = document, win = window, json = JSON.stringify;
  const listen = EventTarget.prototype.addEventListener;
  const valueOf = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
  const rectOf = Element.prototype.getBoundingClientRect;
  const query = Element.prototype.querySelectorAll, queryDoc = Document.prototype.querySelectorAll;
  const visible = (e) => { const r = rectOf.call(e); return r.width > 0 && r.height > 0; };
  const isPassword = (e) => e instanceof HTMLInputElement && e.type === "password";
  const isName = (e) => e instanceof HTMLInputElement && ["text", "email", "tel", ""].includes(e.type);
  const scope = (e) => e.form || doc;
  const inputs = (where) => [...(where === doc ? queryDoc.call(doc, "input") : query.call(where, "input"))];
  const passwords = (where) => inputs(where).filter((e) => isPassword(e) && visible(e));
  // The name field of a login: the one marked as such, or the last text field before the password.
  const nameFor = (password) => {
    const all = inputs(scope(password)).filter(visible);
    const marked = all.find((e) => isName(e) && /username|email/.test(e.autocomplete));
    if (marked) return marked;
    const before = all.slice(0, all.indexOf(password)).filter(isName);
    return before[before.length - 1] || null;
  };
  const isNew = (e) => e.autocomplete === "new-password" || passwords(scope(e)).length > 1;

  let focused = null;
  const place = (e) => {
    const r = rectOf.call(e), k = ratio();
    return [r.left, r.top, r.width, r.height].map((v) => Math.round(v * k));
  };
  const say = (typed) => send("focus", json({ at: place(focused), typed, fresh: isPassword(focused) && isNew(focused) }));
  listen.call(doc, "focusin", (ev) => {
    const e = ev.target;
    const password = isPassword(e) ? e : isName(e) ? passwords(scope(e))[0] : null;
    if (!password || !visible(e)) return;
    focused = e;
    say("");
  }, true);
  // Typing leaves only the names that begin so, and none once there is some of a password: what is offered lies
  // over the next field.
  listen.call(doc, "input", (ev) => {
    if (!ev.isTrusted || !focused || ev.target !== focused) return;
    const typed = valueOf.get.call(focused);
    if (isPassword(focused) && typed) send("blur", "");
    else say(typed);
  }, true);
  const gone = () => { if (focused) { focused = null; send("blur", ""); } };
  listen.call(doc, "focusout", gone, true);
  listen.call(win, "scroll", gone, true);
  listen.call(win, "resize", gone, true);

  // What a form sends: on submit, on Enter in it, on a click on its button.
  let last = "";
  const sent = (from) => {
    const password = passwords(scope(from)).find((p) => valueOf.get.call(p)) || (isPassword(from) ? from : null);
    const secret = password && valueOf.get.call(password);
    if (!secret) return;
    const name = nameFor(password);
    // A new password goes in the last field of the form (the one before is often the old one).
    const all = passwords(scope(password)).map((p) => valueOf.get.call(p)).filter(Boolean);
    const chosen = all.length > 1 ? all[all.length - 1] : secret;
    const what = json({ username: name ? valueOf.get.call(name) : "", password: chosen });
    if (what !== last) { last = what; send("sent", what); }
  };
  listen.call(doc, "submit", (ev) => sent(ev.target.querySelector("input") || ev.target), true);
  listen.call(doc, "keydown", (ev) => { if (ev.key === "Enter" && ev.target instanceof HTMLInputElement) sent(ev.target); }, true);
  listen.call(doc, "click", (ev) => {
    const b = ev.target instanceof Element && ev.target.closest("button,input[type=submit],input[type=button],[role=button]");
    if (b) sent(b.form ? b : passwords(doc)[0] || b);
  }, true);

  const put = (e, value) => {
    valueOf.set.call(e, value);
    for (const type of ["input", "change"]) e.dispatchEvent(new Event(type, { bubbles: true }));
  };
  // From the browser: the picked login, or (no name) a new password for every new-password field.
  return (username, password) => {
    const field = focused && doc.contains(focused) ? focused : passwords(doc)[0];
    if (!field) return;
    const target = isPassword(field) ? field : passwords(scope(field))[0];
    if (username === null) {
      for (const p of passwords(scope(target))) if (p !== target || true) put(p, password);
      return;
    }
    const name = target ? nameFor(target) : isName(field) ? field : null;
    if (name) put(name, username);
    if (target) put(target, password);
  };
}
