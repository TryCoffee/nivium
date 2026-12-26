// Printing: the browser asks the user how, in the desktop's own dialog, gets a PDF made for that paper, and has it printed.

import { tell } from "chrome://nivium/content/pipe.sys.mjs";

const inches = millimetres => millimetres / 25.4;

/** `how`: { path, paper: [width, height], margins: [top, right, bottom, left] }, in millimetres. */
function make(context, how) {
  const settings = Cc["@mozilla.org/gfx/printsettings-service;1"].getService(Ci.nsIPrintSettingsService).createNewPrintSettings();
  // Nothing is to come from a printer or from what was printed before.
  settings.isInitializedFromPrinter = settings.isInitializedFromPrefs = true;
  settings.printerName = "";
  settings.printSilent = true;
  settings.outputFormat = Ci.nsIPrintSettings.kOutputFormatPDF;
  settings.outputDestination = Ci.nsIPrintSettings.kOutputDestinationFile;
  settings.toFileName = how.path;
  settings.paperSizeUnit = Ci.nsIPrintSettings.kPaperSizeInches;
  [settings.paperWidth, settings.paperHeight] = how.paper.map(inches);
  [settings.marginTop, settings.marginRight, settings.marginBottom, settings.marginLeft] = how.margins.map(inches);
  settings.usePageRuleSizeAsPaperSize = false;
  settings.shrinkToFit = true;
  for (const side of ["Top", "Right", "Bottom", "Left"]) {
    settings[`unwriteableMargin${side}`] = 0;
  }
  for (const place of ["Left", "Center", "Right"]) {
    settings[`headerStr${place}`] = settings[`footerStr${place}`] = "";
  }
  return context.print(settings);
}

/** Prints the page in `view`, or a copy of it (a <browser>) that is not needed afterwards. */
export function print(view, copy) {
  if (view.printing || !view.browser) {
    copy?.remove();
    return;
  }
  view.printing = true;
  const id = view.ask("Print", { title: view.browser.contentTitle }, async how => {
    let ok = false;
    try {
      if (how) {
        await make((copy ?? view.browser).browsingContext, how);
        ok = true;
      }
    } catch (e) {
      console.error("gecko: print:", e);
    } finally {
      view.printing = false;
      copy?.remove();
      tell("Printed", { view: view.id, id, ok });
    }
  });
}

/** Whatever is printed, the engine makes a copy of the page first, in the <browser> returned. After `window.print()` it is
 *  ours to print, and the page waits until it is gone. */
export function copyOf(view, info) {
  const own = info?.isForWindowDotPrint;
  if (!info || (own && (view.printing || !view.visible))) {
    return null;
  }
  const browser = view.window.document.createXULElement("browser");
  browser.openWindowInfo = info;
  browser.setAttribute("type", "content");
  const type = info.parent.currentRemoteType;
  if (type) {
    browser.setAttribute("remoteType", type);
    browser.setAttribute("remote", "true");
  }
  browser.style.visibility = "collapse";
  browser.addEventListener("DOMWindowClose", event => {
    event.preventDefault();
    event.stopPropagation();
    browser.remove();
  });
  view.window.document.documentElement.append(browser);
  if (own) {
    // Not before the engine has put the copy in.
    Services.tm.dispatchToMainThread(() => print(view, browser));
  }
  return browser;
}
