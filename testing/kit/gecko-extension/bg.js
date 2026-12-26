// Goes through what the browser does for extensions of Gecko's; reports as the pages do. Started by gext.html (c.js).
let base, home;
const say = text => fetch(base + "/log", { method: "POST", body: "ext " + text });
const once = (event, fits = () => true) => new Promise(resolve => event.addListener(function f(...args) { if (fits(...args)) { event.removeListener(f); resolve(args); } }));
const step = async (name, act) => { try { await say(`${name}: ${await act()}`); } catch (e) { await say(`${name} failed: ${e.message}`); } };

browser.webRequest.onBeforeRequest.addListener(() => ({ cancel: true }), { urls: ["http://*.localhost/ok.js?refuse*"] }, ["blocking"]);
browser.browserAction.onClicked.addListener(async tab => {
  await say(`clicked in ${new URL(tab.url).pathname}, active ${tab.active}`);
  await browser.browserAction.setPopup({ popup: "popup.html" });
  await say("has a popup now");
});
browser.commands.onCommand.addListener(name => say("command " + name));
browser.menus.create({ id: "top", title: "Test menu", contexts: ["page", "link"] });
browser.menus.create({ id: "one", parentId: "top", title: "First" });
browser.menus.create({ id: "two", parentId: "top", title: "Second", contexts: ["link"], type: "checkbox" });
browser.menus.onClicked.addListener((info, tab) => say(`menu ${info.menuItemId}, link ${info.linkUrl ? new URL(info.linkUrl).pathname : "none"}, checked ${info.checked}, tab ${tab.id === home}`));

browser.runtime.onMessage.addListener(async (message, sender) => {
  if (message.say) { await say(message.say); return; }
  if (home) return;
  base = message.start; home = sender.tab.id;
  await say("request " + message.blocked);
  await step("tabs", async () => {
    const [here] = await browser.tabs.query({ active: true, currentWindow: true });
    return `${here.id === home} ${here.active} ${here.title}`;
  });
  await step("made", async () => {
    const loaded = once(browser.tabs.onUpdated, (id, change, tab) => change.status === "complete" && tab.url.endsWith("?made"));
    const tab = await browser.tabs.create({ url: base + "/slow.html?made", active: false });
    await loaded;
    const [title] = await browser.tabs.executeScript(tab.id, { code: "document.title = 'renamed'; document.title" });
    const count = (await browser.tabs.query({ currentWindow: true })).length;
    const gone = once(browser.tabs.onRemoved, id => id === tab.id);
    await browser.tabs.remove(tab.id);
    await gone;
    return `behind ${!tab.active}, ${title}, ${count} tabs, then ${(await browser.tabs.query({ currentWindow: true })).length}`;
  });
  await step("window", async () => {
    const before = (await browser.windows.getAll()).length;
    const made = await browser.windows.create({ url: "options.html", type: "popup", width: 300, height: 300 });
    const during = (await browser.windows.getAll()).length;
    const gone = once(browser.windows.onRemoved, id => id === made.id);
    await browser.windows.remove(made.id);
    await gone;
    return `${during - before} more, ${made.type}, ${made.tabs?.length} tab, then ${(await browser.windows.getAll()).length - before}`;
  });
  await step("front", async () => {
    const other = await browser.tabs.create({ url: base + "/slow.html?front" });
    const back = once(browser.tabs.onActivated, ({ tabId }) => tabId === home);
    await browser.tabs.update(home, { active: true });
    await back;
    await browser.tabs.remove(other.id);
    return (await browser.tabs.get(home)).active;
  });
  await step("picture", async () => (await browser.tabs.captureVisibleTab()).length > 2000);
  await step("kept", async () => { await browser.storage.local.set({ a: 1 }); return (await browser.storage.local.get("a")).a; });
  await step("container", async () => {
    const box = await browser.contextualIdentities.create({ name: "box", color: "blue", icon: "circle" });
    const tab = await browser.tabs.create({ url: base + "/cookie.html", cookieStoreId: box.cookieStoreId });
    const inside = (await browser.tabs.get(tab.id)).cookieStoreId === box.cookieStoreId;
    await browser.tabs.remove(tab.id);
    await browser.contextualIdentities.remove(box.cookieStoreId);
    return inside;
  });
  await step("sign-in", async () => {
    const back = browser.identity.getRedirectURL();
    const answer = await browser.identity.launchWebAuthFlow({ url: `${base}/auth.html?${encodeURIComponent(back)}`, interactive: true });
    return answer.slice(back.length);
  });
  await step("download", async () => {
    const done = once(browser.downloads.onChanged, change => change.state);
    await browser.downloads.download({ url: URL.createObjectURL(new Blob(["from an extension"])), filename: "from-extension.txt" });
    return (await done)[0].state.current;
  });
  await browser.browserAction.setBadgeText({ text: "42", tabId: home });
  await browser.browserAction.setBadgeBackgroundColor({ color: "#c00" });
  await say("ready");
});
