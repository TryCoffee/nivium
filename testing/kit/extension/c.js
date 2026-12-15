chrome.runtime.sendMessage('ping', r => navigator.sendBeacon('/log', 'EXT page script=' + (r || chrome.runtime.lastError.message)));
