browser.runtime.sendMessage({ start: location.origin, blocked: document.documentElement.dataset.script ?? "no script" });
