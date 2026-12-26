// Windows only, where Chromium's engine is CEF's ready-made one: there a page without a background of its own
// counts as see-through, and shows the window's, dark in a dark theme, beneath its black text. (Our own engine needs
// none of this.) Gives such a page what it would have had: `Canvas`, white, or dark if the page is made for that.
(() => {
  if (window !== top) return;
  const sheet = new CSSStyleSheet();
  sheet.replaceSync("@layer { :where(:root) { background-color: Canvas } }");
  const bare = e => {
    const style = e && getComputedStyle(e);
    return !style || (style.backgroundColor === "rgba(0, 0, 0, 0)" && style.backgroundImage === "none");
  };
  const look = () => {
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(s => s !== sheet);
    // What the body has goes for the whole page only as long as the root has none.
    if (bare(document.documentElement) && bare(document.body)) document.adoptedStyleSheets.push(sheet);
  };
  addEventListener("DOMContentLoaded", look, { once: true });
  addEventListener("load", () => { look(); setTimeout(look, 1000); }, { once: true });
})();
