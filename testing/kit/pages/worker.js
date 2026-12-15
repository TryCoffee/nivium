fetch('https://www.google-analytics.com/analytics.js?w',{mode:'no-cors'}).then(()=>postMessage('LOADED'),()=>postMessage('blocked'))
