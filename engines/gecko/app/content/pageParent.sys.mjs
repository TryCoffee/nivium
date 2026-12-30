// The helper's side of page.sys.mjs, and of what the engine asks an interface for: dropdowns and dialogs.

import { ExtensionParent } from "resource://gre/modules/ExtensionParent.sys.mjs";
import { inspect } from "./tools.sys.mjs";
import { tell } from "./pipe.sys.mjs";
import * as rules from "./rules.sys.mjs";
import { FOLDER, REPOST } from "./questions.sys.mjs";
import { save } from "./services.sys.mjs";

const viewOf = actor => actor.browsingContext?.top.embedderElement?.view;

export class NiviumPageParent extends JSWindowActorParent {
  receiveMessage({ name, data }) {
    const view = viewOf(this);
    if (!view) {
      return;
    }
    switch (name) {
      case "Icons":
        // Not those of an extension's popup over the page.
        if (this.browsingContext.top !== view.browser?.browsingContext) {
          break;
        }
        view.icon(data, this.manager.documentPrincipal);
        break;
      case "Open":
        view.newTab(data.url, data.behind);
        break;
      case "Follow":
        this.browsingContext.fixupAndLoadURIString(data, { triggeringPrincipal: this.manager.documentPrincipal });
        break;
      case "Menu":
        this.#menu(view, data);
        break;
    }
  }

  #menu(view, { at, place, link, image, editable, selected, element, about }) {
    const command = (label, name, enabled = true) => ({ label, enabled, run: () => this.sendAsyncMessage("Command", name) });
    const copy = (label, text) => ({ label, run: () => Cc["@mozilla.org/widget/clipboardhelper;1"].getService(Ci.nsIClipboardHelper).copyString(text) });
    const open = (label, url) => ({ label, run: () => view.newTab(url, true) });
    const keep = (label, url) => ({ label, run: () => save(url, this.manager) });
    const groups = [];
    if (link) {
      groups.push([open("Open link in new tab", link), copy("Copy link address", link), keep("Save link", link)]);
    }
    if (image) {
      groups.push([
        open("Open image in new tab", image), { label: "Copy image", run: () => this.sendAsyncMessage("CopyImage") },
        copy("Copy image address", image), keep("Save image", image),
      ]);
    }
    if (editable) {
      groups.push([command("Undo", "cmd_undo"), command("Redo", "cmd_redo")]);
      groups.push([command("Cut", "cmd_cut", selected), command("Copy", "cmd_copy", selected), command("Paste", "cmd_paste"), command("Select all", "cmd_selectAll")]);
    } else if (selected) {
      groups.push([command("Copy", "cmd_copy"), command("Select all", "cmd_selectAll")]);
    }
    if (!groups.length) {
      const { browser } = view;
      groups.push([
        { label: "Back", enabled: browser.canGoBack, run: () => browser.goBack() },
        { label: "Forward", enabled: browser.canGoForward, run: () => browser.goForward() },
        { label: "Reload", run: () => view.reload() },
      ], [command("Select all", "cmd_selectAll")]);
    }
    // Those of extensions, once one has any.
    const { global } = ExtensionParent.apiManager;
    const popup = this.browsingContext.top !== view.browser?.browsingContext;
    const theirs = global?.menusFor?.(view, { ...about, type: popup ? "popup" : "tab", pageUrl: popup ? about.frameUrl : view.url }) ?? [];
    if (theirs.length) {
      groups.push(theirs);
    }
    if (!popup) {
      const hide = { label: "Hide this part of the page", run: () => tell("HideHere", [view.id, place]) };
      groups.push([...(rules.hides(view.url) ? [hide] : []), { label: "Inspect", run: () => inspect(view, element) }]);
    }
    view.menu([...at, 0, 0], groups.flatMap((g, i) => (i ? [null, ...g] : g)), global?.menusGone);
  }
}

/** <select>: the engine's own child side (SelectChild.sys.mjs) talks to this instead of Firefox's menu. */
export class NiviumSelectParent extends JSWindowActorParent {
  #open = null;

  receiveMessage({ name, data }) {
    const view = viewOf(this);
    if (name === "Forms:HideDropDown") {
      if (this.#open !== null) {
        view?.withdraw(this.#open);
        this.#open = null;
      }
      return;
    }
    if (name === "Forms:BlurDropDown-Ping") {
      this.sendAsyncMessage("Forms:BlurDropDown-Pong", {});
      return;
    }
    if (name !== "Forms:ShowDropDown" || !view) {
      return;
    }
    const over = index => {
      this.#open = null;
      if (index !== undefined) {
        this.sendAsyncMessage("Forms:SelectDropDownItem", { value: index, closedWithEnter: false });
      }
      this.sendAsyncMessage("Forms:DismissedDropDown", {});
    };
    const entries = [];
    const add = (options, enabled) => {
      for (const o of options) {
        if (o.display === "none") {
          continue;
        }
        if (o.isHR) {
          entries.push(null);
        } else if (o.isOptGroup) {
          entries.push({ heading: o.textContent });
          add(o.children, enabled && !o.disabled);
        } else {
          entries.push({ label: o.textContent.trim(), enabled: enabled && !o.disabled, chosen: o.index === data.selectedIndex, run: () => over(o.index) });
        }
      }
    };
    add(data.options.options, true);
    const scale = view.window.devicePixelRatio;
    const { left, top, width, height } = data.rect;
    this.#open = view.menu([left, top, width, height].map(n => n * scale), entries, () => over());
  }
}

/** alert(), confirm(), prompt() and "leave this page?" (Prompter.sys.mjs asks for an actor named Prompt). */
export class NiviumPromptParent extends JSWindowActorParent {
  receiveMessage({ name, data: args }) {
    const view = viewOf(this);
    if (name !== "Prompt:Open") {
      return undefined;
    }
    const kinds = {
      alert: "Alert", alertCheck: "Alert", confirm: "Confirm", confirmCheck: "Confirm", confirmEx: "Confirm",
      prompt: { Prompt: args.value ?? "" },
    };
    let kind = kinds[args.promptType];
    let message = args.text ?? "";
    if (args.promptType === "confirmEx" && args.inPermitUnload) {
      kind = { Leave: { reload: !!view?.reloading } };
    } else if (args.title === REPOST) {
      kind = { Question: { title: "Send the form again?", yes: "Send again", no: "Cancel" } };
      message = "This page came from a form. Loading it again repeats what the form did, such as an order.";
    } else if (args.title === FOLDER) {
      kind = { Question: { title: "Upload this folder?", yes: "Upload", no: "Cancel" } };
      message = `The site gets every file in "${args.text}".`;
    }
    const asked = args.promptType === "promptUserAndPass" || args.promptType === "promptPassword";
    if (asked && args.channel) {
      // The server's own kind of login (Basic). It names the server that asks: that may not be the page's.
      const name = args.promptType === "promptPassword" ? null : (args.user ?? "");
      kind = { Login: { site: args.authOrigin, origin: args.channel.URI.prePath, name, safe: !args.isInsecureAuth } };
    }
    if (!view || !kind) {
      return { ...args, ok: false, buttonNumClicked: 1 };
    }
    return new Promise(resolve => {
      this.#id = view.ask("Dialog", { kind, message }, text => {
        const ok = text !== null && text !== undefined;
        if (!ok && kind.Leave) {
          view.stillHere();
        }
        const login = ok && asked ? { user: text.slice(0, text.indexOf("\n")), pass: text.slice(text.indexOf("\n") + 1) } : {};
        resolve({ ...args, ok, buttonNumClicked: ok ? 0 : 1, value: ok ? text : args.value, ...login });
      });
      this.#gone = () => {
        view.withdraw(this.#id);
        resolve({ ...args, ok: false, buttonNumClicked: 1, promptAborted: true });
      };
    });
  }

  #id = 0;
  #gone = () => {};
  didDestroy() {
    this.#gone();
  }
}
