onmessage=e=>e.waitUntil(fetch('https://www.google-analytics.com/analytics.js?sw',{mode:'no-cors'}).then(()=>e.ports[0].postMessage('LOADED'),()=>e.ports[0].postMessage('blocked')))
