browser.tabs.getCurrent().then(t => browser.runtime.sendMessage({ say: "options in tab " + (t.id > 0) }));
