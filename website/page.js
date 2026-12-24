const root = document.documentElement;

// Copy buttons. Where the clipboard cannot be used, the command is selected instead.
for (const button of document.querySelectorAll("[data-copy]")) {
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(button.dataset.copy);
      button.textContent = "Copied";
      setTimeout(() => (button.textContent = "Copy"), 2000);
    } catch {
      getSelection().selectAllChildren(button.previousElementSibling);
    }
  });
}

// The clock, as on the start page.
const clock = document.querySelector(".clock");
function tick() {
  const now = new Date();
  clock.children[0].textContent = now.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  clock.children[0].dateTime = now.toISOString();
  clock.children[1].textContent = now.toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
  setTimeout(tick, 60000 - (now % 60000));
}
tick();
clock.hidden = false;

// The views to pick from.
const NAMES = {
  d13: "Green northern night", d0: "Blue night", d11: "After sunset", d12: "Violet dusk", d19: "Before dawn",
  l0: "Clear morning", l9: "Golden afternoon", l2: "Rose dawn", l15: "Misty day",
};
const group = document.querySelector(".scenes");
function show(scene) {
  root.dataset.scene = scene;
  for (const b of group.children) b.setAttribute("aria-pressed", b.dataset.view === scene);
}
for (const [view, name] of Object.entries(NAMES)) {
  const b = document.createElement("button");
  b.type = "button";
  b.dataset.view = view;
  b.title = name;
  b.setAttribute("aria-label", name);
  b.addEventListener("click", () => show(view));
  group.append(b);
}
show(root.dataset.scene);
light.addEventListener("change", () => show(today()));
