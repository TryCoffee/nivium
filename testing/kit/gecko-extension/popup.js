(async () => {
  const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
  browser.runtime.sendMessage({ say: `popup over ${new URL(tab.url).pathname}, ${innerWidth} x ${innerHeight}` });
  document.getElementById("b").onclick = () => { browser.runtime.sendMessage({ say: "popup closes" }); window.close(); };
})();
