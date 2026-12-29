// What the browser's rules say about a request, before it goes out. The engine has a blocker of its own (rules.sys.mjs), but
// that never looks at what a site asks of itself, and knows other servers only by their site. It gives us a head start: what it
// refuses is not even looked up. Pages: tracking codes in their addresses ("?utm_source=...") are taken out, some are not to be
// opened, and some may not load everything. And in place of some things that are blocked, a page gets something harmless.

import { ask } from "chrome://nivium/content/pipe.sys.mjs";
import { viewOf } from "chrome://nivium/content/media.sys.mjs";

const { nsIContentPolicy: types } = Ci;
/** What filter lists call a kind of request. */
const KINDS = new Map([
  [types.TYPE_DOCUMENT, "document"], [types.TYPE_SUBDOCUMENT, "sub_frame"], [types.TYPE_SCRIPT, "script"], [types.TYPE_STYLESHEET, "stylesheet"],
  [types.TYPE_IMAGE, "image"], [types.TYPE_IMAGESET, "image"], [types.TYPE_FONT, "font"], [types.TYPE_MEDIA, "media"], [types.TYPE_OBJECT, "object"],
  [types.TYPE_XMLHTTPREQUEST, "xmlhttprequest"], [types.TYPE_FETCH, "xmlhttprequest"], [types.TYPE_BEACON, "ping"], [types.TYPE_PING, "ping"],
  [types.TYPE_WEBSOCKET, "websocket"], [types.TYPE_CSP_REPORT, "csp_report"],
]);
const LIMITS = "nivium-limits";
const STAND_IN = "nivium-stand-in";

/** The numbers of requests that the engine refuses, and whether that is left to us. It says so just before `starting` sees them. */
const refused = new Map();
/** Addresses for which something stands in, or that the engine was wrong about. What it has refused cannot be answered any
 * more: it is asked for once more, and that request is left to us. Not all are from the start: the engine would look up the
 * servers' addresses. */
const again = new Set();
const refusing = {
  observe(blocked) {
    for (const seen of [refused, again]) {
      if (seen.size > 1000) {
        seen.clear();
      }
    }
    const { channelId, url } = blocked.QueryInterface(Ci.nsIUrlClassifierBlockedChannel);
    const ours = again.has(url);
    if (ours) {
      blocked.replace();
    }
    refused.set(channelId, ours);
  },
};

/** Answers a request with what is in this "data:" address, for the page to read wherever it seems to come from. */
function standIn(channel, data, origin) {
  const [, kind, body] = data.match(/^data:([^,]*);base64,(.*)$/s);
  const answer = Cc["@mozilla.org/network/replaced-http-response;1"].createInstance(Ci.nsIReplacedHttpResponse);
  answer.init();
  answer.responseStatus = 200;
  answer.responseStatusText = "OK";
  answer.responseBody = atob(body);
  for (const [name, value] of [["Content-Type", kind], ["Cache-Control", "no-store"], ...readable(origin)]) {
    answer.setResponseHeader(name, value, false);
  }
  channel.QueryInterface(Ci.nsIHttpChannelInternal).setResponseOverride(answer);
}

const readable = origin => [["Access-Control-Allow-Origin", origin], ["Access-Control-Allow-Credentials", "true"]];

/** What there is to ask the browser about a request; `null`: nothing. */
function question(channel, blocked) {
  const { externalContentPolicyType: type, triggeringPrincipal: from, loadingPrincipal, browsingContext } = channel.loadInfo;
  const itself = type === types.TYPE_DOCUMENT;
  const framed = type === types.TYPE_SUBDOCUMENT;
  const asking = itself || framed ? from : (loadingPrincipal ?? from);
  // A form that is sent cannot be led elsewhere. The browser and extensions may ask for what they like.
  if (!blocked && (itself ? channel.requestMethod !== "GET" : !framed && (!asking || asking.isSystemPrincipal || asking.isAddonOrExpandedAddonPrincipal))) {
    return null;
  }
  const kind = KINDS.get(type) ?? "other";
  const url = kind === "websocket" ? channel.URI.spec.replace(/^http/, "ws") : channel.URI.spec;
  const asker = asking?.isContentPrincipal ? asking.spec : null;
  // Some workers belong to no page.
  const page = (!itself && (browsingContext?.top.currentWindowGlobal?.documentURI?.spec ?? asker)) || url;
  const view = viewOf(browsingContext);
  return {
    itself, framed, view, origin: asker ? asking.originNoSuffix : "null",
    value: { view: view?.id ?? null, url, page, source: asker ?? page, kind, method: channel.requestMethod },
  };
}

function starting(channel) {
  if (!(channel instanceof Ci.nsIHttpChannel)) {
    return;
  }
  const { channelId } = channel.QueryInterface(Ci.nsIIdentChannel);
  const blocked = refused.has(channelId);
  const ours = refused.get(channelId);
  refused.delete(channelId);
  const about = question(channel, blocked);
  if (!about) {
    return;
  }
  const { itself, framed, view, origin } = about;
  const bag = channel.QueryInterface(Ci.nsIWritablePropertyBag2).QueryInterface(Ci.nsIPropertyBag2);
  if (ours && bag.hasKey(STAND_IN)) {
    standIn(channel, bag.getPropertyAsAUTF8String(STAND_IN), origin);
    return;
  }
  // Whether it goes out unless we stop it.
  const free = !blocked || ours;
  const refuse = () => free && channel.cancel(itself ? Cr.NS_BINDING_ABORTED : Cr.NS_ERROR_TRACKING_URI);
  const askAgain = () => {
    again.add(channel.URI.spec);
    channel.redirectTo(channel.URI);
  };
  channel.suspend();
  ask("Address", about.value).then(answer => {
    const instead = answer.url?.startsWith("data:");
    if (!itself && (answer.stop || instead)) {
      view?.refused(channel.URI.prePath);
    }
    if (answer.stop) {
      refuse();
    } else if (instead && free) {
      standIn(channel, answer.url, origin);
    } else if (instead) {
      bag.setPropertyAsAUTF8String(STAND_IN, answer.url);
      channel.loadFlags |= Ci.nsIRequest.LOAD_NO_NETWORK_IO;
      askAgain();
      for (const [name, value] of readable(origin)) {
        channel.setResponseHeader(name, value, false);
      }
    } else if (!free) {
      askAgain();
    } else if (answer.url && (itself || framed)) {
      channel.redirectTo(Services.io.newURI(answer.url));
    } else if (answer.limits) {
      bag.setPropertyAsAUTF8String(LIMITS, answer.limits);
    }
  }).catch(e => {
    refuse();
    console.error("gecko: address:", e);
  }).finally(() => channel.resume());
}

/** The answer is here: before the page is made of it, it gets its limits, besides those it has. */
function answered(channel) {
  if (channel instanceof Ci.nsIHttpChannel && channel instanceof Ci.nsIPropertyBag2 && channel.hasKey(LIMITS)) {
    channel.setResponseHeader("Content-Security-Policy", channel.getPropertyAsAUTF8String(LIMITS), true);
  }
}

export function watch() {
  Services.obs.addObserver(starting, "http-on-modify-request");
  for (const topic of ["http-on-examine-response", "http-on-examine-cached-response", "http-on-examine-merged-response"]) {
    Services.obs.addObserver(answered, topic);
  }
  Cc["@mozilla.org/url-classifier/channel-classifier-service;1"].getService(Ci.nsIChannelClassifierService).addListener(refusing);
}
