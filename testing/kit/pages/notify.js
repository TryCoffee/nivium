self.onnotificationclick=e=>{e.notification.close();e.waitUntil(fetch('/log',{method:'POST',body:'worker heard click'}))};
