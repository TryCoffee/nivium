fetch('https://static.hotjar.com/c/hotjar-1.js?w',{mode:'no-cors'}).then(()=>postMessage('LOADED'),()=>postMessage('blocked'))
