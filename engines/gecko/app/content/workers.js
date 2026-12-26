"use strict";
// In every process with pages: see vary.sys.mjs.
if (Services.appinfo.processType !== Services.appinfo.PROCESS_TYPE_DEFAULT) {
  ChromeUtils.importESModule("chrome://nivium/content/vary.sys.mjs").watchWorkers();
}
