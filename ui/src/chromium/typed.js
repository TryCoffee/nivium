// Runs in every page before its own scripts: remembers the fields the user has typed something into, to say, before the page
// gives its memory back, whether any of that is still there. `late`: it did not run then, so what differs from what the
// page itself put into its fields counts. (Gecko: `page.sys.mjs`.)
() => {
  const doc = document, win = window;
  // Fields for searching: what is in them is nothing to lose.
  const SEARCH = "[type=search], [role=search] *, [role=searchbox], [name=q], [name=query], [name=search], [name=search_query]";
  const filled = (e) => e.isConnected && !!(e.value ?? e.textContent)?.trim() && !e.matches(SEARCH);
  let typed = [];
  EventTarget.prototype.addEventListener.call(win, "input", (event) => {
    if (!event.isTrusted) return;
    const e = event.composedPath()[0];
    if (!typed.includes(e)) typed = typed.filter((t) => t.isConnected).concat(e);
  }, true);
  return (late) => {
    // A page that is one large field, as in many editors.
    if (doc.designMode === "on" || doc.body?.isContentEditable) return !!doc.body.textContent.trim();
    if (late) return [...doc.querySelectorAll("input, textarea, [contenteditable]")].some((e) => e.type !== "hidden" && e.value !== (e.defaultValue ?? null) && filled(e));
    // What hides its fields from everyone (a closed shadow root) may still have something in them.
    return typed.some((e) => filled(e) || (e.isConnected && !("value" in e) && !e.isContentEditable));
  };
}
