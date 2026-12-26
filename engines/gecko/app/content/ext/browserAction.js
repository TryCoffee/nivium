/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// An extension's button, which the browser draws (extensions.sys.mjs). After ext-browserAction.js of Firefox for Android.

var { BrowserActionBase } = ChromeUtils.importESModule("resource://gre/modules/ExtensionActions.sys.mjs");
var buttons = ChromeUtils.importESModule("chrome://nivium/content/extensions.sys.mjs");

/** What a button has been given for a whole window hangs on one of these. */
const places = new DefaultMap(group => ({ group }));

class BrowserAction extends BrowserActionBase {
  constructor(extension, clicked) {
    super(new TabContext(target => this.getContextData(target.browser ? places.get(target.group) : null)), extension);
    this.clicked = clicked;
  }

  updateOnChange(target) {
    buttons.changed(this, target?.browser ? target : null);
  }

  /** What the browser shows for a tab. */
  look(view) {
    const { title, icon, badgeText, badgeBackgroundColor } = this.getContextData(view);
    const badge = badgeText ? { text: badgeText, back: badgeBackgroundColor, front: this.getTextColor(this.getContextData(view)) } : null;
    return { title, icon, badge, on: !!this.isShownForTab(view) };
  }

  getTab(id) {
    return id == null ? null : tabTracker.getTab(id);
  }

  getWindow(id) {
    return id == null ? null : places.get(windowTracker.getId(windowTracker.getWindow(id)));
  }

  dispatchClick(view, info) {
    this.clicked(view, info);
  }

  /** By a shortcut of the extension's (ExtensionShortcuts.sys.mjs). */
  triggerAction(window) {
    buttons.trigger(viewOf(window), this);
  }

  isPanelShownBlockingOpenPopup(window) {
    return !!viewOf(window)?.popup;
  }
}

this.browserAction = class extends ExtensionAPIPersistent {
  static for(extension) {
    return buttons.actions.get(extension.id);
  }

  async onManifestEntry() {
    const { extension } = this;
    this.action = new BrowserAction(extension, (view, info) => this.emit("click", view, info));
    await this.action.loadIconData();
    if (!extension.hasShutdown) {
      buttons.add(extension, this.action);
    }
  }

  onShutdown() {
    this.action.onShutdown();
    buttons.remove(this.extension);
  }

  PERSISTENT_EVENTS = {
    onClicked: ({ context, fire }) => {
      const listener = async (_, view, info) => {
        if (fire.wakeup) {
          await fire.wakeup();
        }
        if (view.browser) {
          context.withPendingBrowser(view.browser, () => fire.sync(this.extension.tabManager.convert(view), info ?? { modifiers: [], button: 0 }));
        }
      };
      this.on("click", listener);
      return {
        unregister: () => this.off("click", listener),
        convert(other, otherContext) {
          fire = other;
          context = otherContext;
        },
      };
    },
    onUserSettingsChanged: () => ({ unregister() {}, convert() {} }),
  };

  getAPI(context) {
    const { extension } = context;
    const { action } = this;
    const event = name => new EventManager({ context, module: "browserAction", event: name, inputHandling: true, extensionApi: this }).api();
    return {
      [extension.manifestVersion < 3 ? "browserAction" : "action"]: {
        ...action.api(context),
        onClicked: event("onClicked"),
        onUserSettingsChanged: event("onUserSettingsChanged"),
        getUserSettings: () => ({ isOnToolbar: true }),
        openPopup: options => {
          const window = options?.windowId == null ? windowTracker.getCurrentWindow(context) : windowTracker.getWindow(options.windowId, context);
          const view = pages.top(windowTracker.getId(window));
          if (view !== pages.active) {
            throw new ExtensionError(BrowserActionBase.ERROR_WIN_NOT_FOCUSED);
          }
          if (action.getPopupUrl(view, true)) {
            action.throwIfOpenPopupIsBlockedByAnyAction(window);
            buttons.trigger(view, action);
          }
        },
      },
    };
  }
};

global.browserActionFor = this.browserAction.for;
