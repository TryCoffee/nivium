onmessage=e=>e.waitUntil(fetch('https://static.hotjar.com/c/hotjar-1.js?sw',{mode:'no-cors'}).then(()=>e.ports[0].postMessage('LOADED'),()=>e.ports[0].postMessage('blocked')))
