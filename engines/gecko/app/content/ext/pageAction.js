/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

"use strict";

// A button that counts for some pages only: Firefox has those in the address field, the browser beside the others.
// After ext-pageAction.js of Firefox for Android.

var { PageActionBase } = ChromeUtils.importESModule("resource://gre/modules/ExtensionActions.sys.mjs");

class PageAction extends PageActionBase {
  constructor(extension, clicked) {
    super(new TabContext(() => this.getContextData(null)), extension);
    this.clicked = clicked;
  }

  updateOnChange(target) {
    buttonsOfPages.changed(this, target?.browser ? target : null);
  }

  look(view) {
    const { title, icon } = this.getContextData(view);
    return { title, icon, badge: null, on: !!this.isShownForTab(view) };
  }

  getTab(id) {
    return id == null ? null : tabTracker.getTab(id);
  }

  dispatchClick(view, info) {
    this.clicked(view, info);
  }

  triggerAction(window) {
    buttonsOfPages.trigger(viewOf(window), this);
  }

  isPanelShownBlockingOpenPopup(window) {
    return !!viewOf(window)?.popup;
  }
}

var buttonsOfPages = ChromeUtils.importESModule("chrome://nivium/content/extensions.sys.mjs");

this.pageAction = class extends ExtensionAPIPersistent {
  static for(extension) {
    return buttonsOfPages.actions.get(extension.id);
  }

  async onManifestEntry() {
    const { extension } = this;
    this.action = new PageAction(extension, (view, info) => this.emit("click", view, info));
    await this.action.loadIconData();
    // With both, the other one is the button.
    if (!extension.hasShutdown && !extension.manifest.browser_action && !extension.manifest.action) {
      buttonsOfPages.add(extension, this.action);
    }
  }

  onShutdown() {
    this.action.onShutdown();
    buttonsOfPages.remove(this.extension);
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
  };

  getAPI(context) {
    const { action } = this;
    return {
      pageAction: {
        ...action.api(context),
        onClicked: new EventManager({ context, module: "pageAction", event: "onClicked", inputHandling: true, extensionApi: this }).api(),
        openPopup: () => {
          if (action.getPopupUrl(pages.active, true)) {
            buttonsOfPages.trigger(pages.active, action);
          }
        },
      },
    };
  }
};

global.pageActionFor = this.pageAction.for;
