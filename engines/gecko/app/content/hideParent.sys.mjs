// The helper's side of hide.sys.mjs: takes its questions to the browser.

import { ask } from "chrome://nivium/content/helper.sys.mjs";

export class NiviumHideParent extends JSWindowActorParent {
  receiveMessage({ data }) {
    const page = this.browsingContext?.top.currentWindowGlobal?.documentURI?.spec ?? data.url;
    return ask("Page", { ...data, page: this.browsingContext?.parent ? page : data.url });
  }
}
