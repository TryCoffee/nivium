const log = t => fetch('http://127.0.0.1:8123/log', { method: 'POST', body: t });
chrome.tabs.query({ active: true, currentWindow: true }).then(t => { o.textContent = t.map(t => t.url).join(); log('EXT popup sees=' + o.textContent) });
b.onclick = () => chrome.tabs.create({ url: 'http://sub.news.localhost:8123/welcome.html' });
