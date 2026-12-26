const root = document.documentElement, find = (what) => document.querySelector(what);
const still = matchMedia("(prefers-reduced-motion: reduce)");

// The view: drawn live where that goes smoothly, as a picture otherwise. Of each kind of light: the view that has a
// picture, and its colour of the nearest trees, on which the page stands (style.css).
const KINDS = { dark: ["d0", "d11", "d12", "d13", "d19"], light: ["l0", "l9", "l2", "l15"] };
const NAMES = {
  d13: "Green northern night", d0: "Blue night", d11: "After sunset", d12: "Violet dusk", d19: "Before dawn",
  l0: "Clear morning", l9: "Golden afternoon", l2: "Rose dawn", l15: "Misty day",
};
const canvas = find(".start canvas"), group = find(".scenes");
let live = null, shown = 0;

const ground = () => getComputedStyle(root).getPropertyValue("--ground").match(/[0-9a-f]{2}/gi).map((c) => parseInt(c, 16));
function mark(scene) {
  root.dataset.scene = scene;
  for (const b of group.children) b.setAttribute("aria-pressed", b.dataset.view === scene);
}
function show(scene, number = +scene.slice(1)) {
  const dark = scene[0] === "d";
  if (live && scene === root.dataset.scene && number === shown) return;
  shown = number;
  if (!live || live.paused) { mark(scene); live?.show(number, dark); return; }
  let from, to;
  live.turn(number, dark, (t) => {
    if (!from) {
      from = ground();
      const before = root.dataset.scene;
      root.dataset.scene = scene; to = ground(); root.dataset.scene = before;
    }
    if (t >= 0.5 && root.dataset.scene !== scene) mark(scene);
    if (t < 1) root.style.setProperty("--ground", `#${from.map((c, i) => Math.round(c + (to[i] - c) * t).toString(16).padStart(2, "0")).join("")}`);
    else root.style.removeProperty("--ground");
  });
}

for (const [view, name] of Object.entries(NAMES)) {
  const b = document.createElement("button");
  b.type = "button"; b.dataset.view = view; b.title = name; b.setAttribute("aria-label", name);
  b.addEventListener("click", () => show(view));
  group.append(b);
}
mark(root.dataset.scene);
light.addEventListener("change", () => show(today()));

find(".tools").hidden = false;
find(".another").addEventListener("click", () => {
  const now = root.dataset.scene, kinds = KINDS[now[0] === "d" ? "dark" : "light"];
  if (!live) return show(kinds[(kinds.indexOf(now) + 1) % kinds.length]);
  // Any number is a view: one with another light, and with its sun not behind the name.
  const sky = canvas.getBoundingClientRect(), name = find("h1").getBoundingClientRect(), scale = Math.max(sky.width / 2560, sky.height / 1440);
  let number, hidden, tries = 0;
  do {
    number = Math.floor(Math.random() * 1e6);
    const [x, y] = sunOf(number, now[0] === "d"), left = sky.width / 2 + (x - 1280) * scale, top = sky.height - (1440 - y) * scale, room = 50 * scale;
    hidden = left > name.left - room && left < name.right + room && top > name.top - sky.top - room && top < name.bottom - sky.top + room;
  } while (++tries < 99 && (hidden || kinds[number % kinds.length] === now));
  show(kinds[number % kinds.length], number);
});
const pause = find(".pause");
pause.addEventListener("click", () => {
  live.paused = !live.paused;
  pause.setAttribute("aria-pressed", live.paused);
});

function start() {
  if (live || still.matches) return;
  live = landscape(canvas);
  if (!live) return;
  shown = +root.dataset.scene.slice(1);
  live.show(shown, root.dataset.scene[0] === "d");
  pause.hidden = false;
}
still.addEventListener("change", () => {
  if (!live) return start();
  live.paused = still.matches;
  pause.setAttribute("aria-pressed", live.paused);
});
// Once everything else is there.
addEventListener("load", () => (window.requestIdleCallback ?? setTimeout)(start));

// Copy buttons. Where the clipboard cannot be used, the command is selected instead.
for (const button of document.querySelectorAll("[data-copy]")) {
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(button.dataset.copy);
      button.textContent = "Copied";
      setTimeout(() => (button.textContent = "Copy"), 2000);
      if (live && !live.paused) live.visit();
    } catch {
      getSelection().selectAllChildren(button.previousElementSibling);
    }
  });
}

// The clock, as on the start page.
const clock = find(".clock");
function tick() {
  const now = new Date();
  clock.children[0].textContent = now.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  clock.children[0].dateTime = now.toISOString();
  clock.children[1].textContent = now.toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
  setTimeout(tick, 60000 - (now % 60000));
}
tick();
clock.hidden = false;

// The same page in another engine. Shown once by itself when it comes into sight, unless the reader is quicker.
const stage = find(".window"), engines = ["chromium", "ladybird", "gecko", "servo"];
let turn = 0;
function engine(name) {
  const on = stage.querySelector(".on"), next = stage.querySelector(`[data-engine="${name}"]`);
  if (on === next) return;
  for (const i of stage.children) i.classList.remove("was");
  on.classList.replace("on", "was"); next.classList.add("on");
  stage.classList.remove("moving"); void stage.offsetWidth; stage.classList.add("moving");
  stage.dataset.engine = name;
  for (const b of document.querySelectorAll(".switch button")) b.setAttribute("aria-pressed", b.dataset.engine === name);
}
for (const b of document.querySelectorAll(".switch button")) b.addEventListener("click", () => { clearTimeout(turn); turn = -1; engine(b.dataset.engine); });
new IntersectionObserver(([e], self) => {
  if (!e.isIntersecting) return;
  self.disconnect();
  for (const i of stage.querySelectorAll("img")) i.loading = "eager";
  if (still.matches) return;
  let n = 0;
  const go = () => { if (turn === -1) return; engine(engines[++n % engines.length]); if (n < engines.length) turn = setTimeout(go, 2600); };
  if (turn !== -1) turn = setTimeout(go, 1600);
}, { threshold: 0.45 }).observe(stage);
