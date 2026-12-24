// The day's view, set before the page is drawn. As on the browser's start page: another one each day, by day or by night
// as the desktop's theme says.
const SCENES = { dark: ["d13", "d0", "d11", "d12", "d19"], light: ["l0", "l9", "l2", "l15"] };
const light = matchMedia("(prefers-color-scheme: light)");
function today() {
  const now = new Date(), day = Math.floor((now - now.getTimezoneOffset() * 60000) / 86400000);
  const scenes = light.matches ? SCENES.light : SCENES.dark;
  return scenes[day % scenes.length];
}
document.documentElement.dataset.scene = today();
