// Tracking codes in the addresses of pages ("?utm_source=..."): the browser's rules take them out before anything is sent,
// as in Chromium's tabs. The engine does so by itself only for a few names, on the way from one site to another.

import { ask } from "chrome://nivium/content/pipe.sys.mjs";

const { TYPE_DOCUMENT, TYPE_SUBDOCUMENT } = Ci.nsIContentPolicy;

function starting(channel) {
  if (!(channel instanceof Ci.nsIHttpChannel) || !channel.URI.query || channel.requestMethod !== "GET") {
    return;
  }
  const { externalContentPolicyType: type, triggeringPrincipal: from, browsingContext } = channel.loadInfo;
  if (type !== TYPE_DOCUMENT && type !== TYPE_SUBDOCUMENT) {
    return;
  }
  const frame = type === TYPE_SUBDOCUMENT;
  const url = channel.URI.spec;
  const page = (frame && browsingContext?.top.currentWindowGlobal?.documentURI?.spec) || url;
  channel.suspend();
  ask("Address", { url, page, source: from?.isContentPrincipal ? from.spec : page, frame }).then(answer => {
    if (answer.url) {
      channel.redirectTo(Services.io.newURI(answer.url));
    }
  }).catch(e => console.error("gecko: address:", e)).finally(() => channel.resume());
}

export const watch = () => Services.obs.addObserver(starting, "http-on-modify-request");
