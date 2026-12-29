// What the browser's rules say about a request, beyond whether it is blocked (that the engine does itself: rules.sys.mjs).
// Pages: tracking codes in their addresses ("?utm_source=...") are taken out before anything is sent, some are not to be
// opened, and some may not load everything. And in place of some things that are blocked, a page gets something harmless.

import { ask } from "chrome://nivium/content/pipe.sys.mjs";
import { viewOf } from "chrome://nivium/content/media.sys.mjs";

const { nsIContentPolicy: types } = Ci;
/** What filter lists call a kind of request. */
const KINDS = new Map([
  [types.TYPE_DOCUMENT, "document"], [types.TYPE_SUBDOCUMENT, "sub_frame"], [types.TYPE_SCRIPT, "script"], [types.TYPE_STYLESHEET, "stylesheet"],
  [types.TYPE_IMAGE, "image"], [types.TYPE_IMAGESET, "image"], [types.TYPE_FONT, "font"], [types.TYPE_MEDIA, "media"], [types.TYPE_OBJECT, "object"],
  [types.TYPE_XMLHTTPREQUEST, "xmlhttprequest"], [types.TYPE_FETCH, "xmlhttprequest"], [types.TYPE_BEACON, "ping"], [types.TYPE_PING, "ping"],
]);
const LIMITS = "nivium-limits";
const STAND_IN = "nivium-stand-in";

/** The numbers of requests that the engine refuses, and whether that is left to us. It says so just before `starting` sees them. */
const refused = new Map();
/** Addresses for which something stands in. What the engine has refused cannot be answered any more: it is asked for once
 * more, and that request is left to us. Not all are from the start: the engine would look up the servers' addresses. */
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

function starting(channel) {
  if (!(channel instanceof Ci.nsIHttpChannel)) {
    return;
  }
  const { channelId } = channel.QueryInterface(Ci.nsIIdentChannel);
  const blocked = refused.has(channelId);
  const ours = refused.get(channelId);
  refused.delete(channelId);
  const { externalContentPolicyType: type, triggeringPrincipal: from, loadingPrincipal, browsingContext } = channel.loadInfo;
  const itself = type === types.TYPE_DOCUMENT;
  if (!blocked && (channel.requestMethod !== "GET" || !(itself || type === types.TYPE_SUBDOCUMENT))) {
    return;
  }
  const url = channel.URI.spec;
  const page = (!itself && browsingContext?.top.currentWindowGlobal?.documentURI?.spec) || url;
  const asking = itself || type === types.TYPE_SUBDOCUMENT ? from : (loadingPrincipal ?? from);
  const source = asking?.isContentPrincipal ? asking.spec : page;
  const origin = asking?.isContentPrincipal ? asking.originNoSuffix : "null";
  const bag = channel.QueryInterface(Ci.nsIWritablePropertyBag2).QueryInterface(Ci.nsIPropertyBag2);
  if (ours && bag.hasKey(STAND_IN)) {
    standIn(channel, bag.getPropertyAsAUTF8String(STAND_IN), origin);
    return;
  }
  const refuse = () => ours && channel.cancel(Cr.NS_ERROR_TRACKING_URI);
  channel.suspend();
  ask("Address", { view: viewOf(browsingContext)?.id ?? null, url, page, source, kind: KINDS.get(type) ?? "other" }).then(answer => {
    if (answer.stop) {
      channel.cancel(Cr.NS_BINDING_ABORTED);
    } else if (answer.url?.startsWith("data:")) {
      if (ours) {
        standIn(channel, answer.url, origin);
        return;
      }
      again.add(url);
      bag.setPropertyAsAUTF8String(STAND_IN, answer.url);
      channel.loadFlags |= Ci.nsIRequest.LOAD_NO_NETWORK_IO;
      channel.redirectTo(channel.URI);
      for (const [name, value] of readable(origin)) {
        channel.setResponseHeader(name, value, false);
      }
    } else if (blocked) {
      refuse();
    } else if (answer.url) {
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
