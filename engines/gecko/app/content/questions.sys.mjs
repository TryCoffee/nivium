// What the engine asks by itself, not for a page's alert() or confirm(). The words are in pageParent.sys.mjs: page
// processes ask some of this too, and only name the question.

const { MODAL_TYPE_CONTENT, STD_OK_CANCEL_BUTTONS } = Ci.nsIPromptService;

/** Told apart by their titles: a page cannot set one. */
export const REPOST = "nivium:repost";
export const FOLDER = "nivium:folder";

class Questions {
  QueryInterface = ChromeUtils.generateQI(["nsIPromptCollection"]);

  /** Leave a page that says it has unsaved changes? Asked in the browser's process. */
  async asyncBeforeUnloadCheck(context) {
    if (!context?.ancestorsAreCurrent) {
      return true;
    }
    const answer = await Services.prompt.asyncConfirmEx(
      context, MODAL_TYPE_CONTENT, null, null, STD_OK_CANCEL_BUTTONS, null, null, null, null, false, { inPermitUnload: true });
    return answer.QueryInterface(Ci.nsIPropertyBag2).get("buttonNumClicked") === 0;
  }

  /** Send a form again, to load the page that came of it? */
  confirmRepost(context) {
    return this.#sure(context, REPOST, "");
  }

  confirmFolderUpload(context, name) {
    return this.#sure(context, FOLDER, name);
  }

  #sure(context, which, name) {
    return Services.prompt.confirmExBC(context, MODAL_TYPE_CONTENT, which, name, STD_OK_CANCEL_BUTTONS, null, null, null, null, {}) === 0;
  }
}

export function provide() {
  Components.manager.QueryInterface(Ci.nsIComponentRegistrar).registerFactory(
    Components.ID("{5c4f8f0a-6b0e-4d53-9d7c-0e1a3c1f7a06}"), "", "@mozilla.org/embedcomp/prompt-collection;1",
    { createInstance: iid => new Questions().QueryInterface(iid) });
}
