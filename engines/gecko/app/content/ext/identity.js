/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// Signing in to a service for an extension. After the engine's own ext-identity.js, which opens a window of Firefox's: here
// it is a tab, which closes once the service sends the answer to the extension's address.

XPCOMUtils.defineLazyGlobalGetters(this, ["XMLHttpRequest", "ChannelWrapper"]);

/** Where a request for this address leads without a user: null if it stays there. */
const silent = (url, redirectURI) =>
  new Promise((resolve, reject) => {
    const request = new XMLHttpRequest({ mozAnon: false });
    request.open("GET", url);
    // The answer's address does not exist: the request to it must not go out.
    request.channel.notificationCallbacks = {
      QueryInterface: ChromeUtils.generateQI(["nsIInterfaceRequestor", "nsIChannelEventSync"]),
      getInterface: ChromeUtils.generateQI(["nsIChannelEventSink"]),
      asyncOnChannelRedirect(from, to, flags, callback) {
        if (to.URI.spec.startsWith(redirectURI)) {
          resolve(to.URI.spec);
          callback.onRedirectVerifyCallback(Cr.NS_BINDING_ABORTED);
        } else {
          callback.onRedirectVerifyCallback(Cr.NS_OK);
        }
      },
    };
    request.onload = () => resolve(null);
    request.onerror = () => (request.status ? reject({ message: "Invalid request" }) : resolve(null));
    request.send();
  });

const inTab = async (context, url, redirectURI) => {
  const view = await openTab(context, url);
  const requests = Cc["@mozilla.org/network/http-activity-distributor;1"].getService(Ci.nsIHttpActivityDistributor);
  return new Promise((resolve, reject) => {
    const done = () => {
      requests.removeObserver(watch);
      pages.off("removed", closed);
    };
    const closed = (_, which) => {
      if (which === view) {
        done();
        reject({ message: "User cancelled or denied access." });
      }
    };
    const watch = {
      observeActivity(channel) {
        if (!(channel instanceof Ci.nsIChannel) || !channel.URI?.spec.startsWith(redirectURI)) {
          return;
        }
        const wrapper = ChannelWrapper.get(channel);
        if (wrapper.browserElement === view.browser) {
          wrapper.cancel(Cr.NS_ERROR_ABORT, Ci.nsILoadInfo.BLOCKING_REASON_NONE);
          done();
          view.leave();
          resolve(channel.URI.spec);
        }
      },
    };
    requests.addObserver(watch);
    pages.on("removed", closed);
  });
};

this.identity = class extends ExtensionAPI {
  getAPI(context) {
    const flow = async ({ url, interactive }, redirectURI) => {
      const answer = await silent(url, redirectURI);
      if (answer || interactive) {
        return answer ?? inTab(context, url, redirectURI);
      }
      throw { message: "Requires user interaction" };
    };
    return {
      identity: {
        launchWebAuthFlowInParent(details, redirectURI) {
          const promise = flow(details, redirectURI).catch(e => Promise.reject({ message: e.message }));
          if (context.isBackgroundContext) {
            context.extension.emit("background-script-idle-waituntil", { promise, reason: "launchWebAuthFlow" });
          }
          return promise;
        },
      },
    };
  }
};
