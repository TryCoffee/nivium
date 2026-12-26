"use strict";
// In every process with pages: see vary.sys.mjs and questions.sys.mjs.
if (Services.appinfo.processType !== Services.appinfo.PROCESS_TYPE_DEFAULT) {
  ChromeUtils.importESModule("chrome://nivium/content/questions.sys.mjs").provide();
  ChromeUtils.importESModule("chrome://nivium/content/vary.sys.mjs").watchWorkers();
}
