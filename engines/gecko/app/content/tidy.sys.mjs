// Extensions that send a lot to pages: the engine keeps each message until its answer is there. If a page never answers, it
// keeps it until both sides have cleaned up, and does not see by itself how much that is: one of 20 MB every 15 seconds
// filled gigabytes, here as in Firefox. So: if it has grown a lot, everything is cleaned up, pages only if they must.

import { setInterval, setTimeout } from "resource://gre/modules/Timer.sys.mjs";

const EVERY = 60_000;
const GROWN = 256 * 2 ** 20;
const wait = ms => new Promise(done => setTimeout(done, ms));
const script = (test, run) => `data:application/javascript,${encodeURIComponent(`if (${test}) { ${run} }`)}`;
const clean = test => Services.ppmm.loadProcessScript(script(`/^${test}/.test(Services.appinfo.remoteType ?? "")`, "Cu.forceGC();"), false);

/** What the engine's main process and that of the extensions take; null without extensions. */
async function size() {
  const all = await ChromeUtils.requestProcInfo();
  const theirs = all.children.filter(child => child.type === "extension");
  return theirs.length ? theirs.reduce((sum, child) => sum + child.memory, all.memory) : null;
}

/** An answer that will never come is given up first where it was waited for, then here. */
async function ours() {
  clean("extension");
  await wait(1000);
  Cu.forceGC();
  await wait(1000);
  return size();
}

let least = null;
let busy = false;
async function look() {
  const now = await size();
  if (now === null || least === null || now < least) {
    least = now;
  } else if (now > least + GROWN) {
    // Measured from where it began to grow: the extensions' own rubbish goes at once, and would hide what pages still hold.
    const began = least;
    least = await ours();
    if (least !== null && least > began + GROWN / 2) {
      clean("web");
      await wait(1000);
      least = await ours();
    }
  }
}

export function start() {
  setInterval(() => {
    if (!busy) {
      busy = true;
      look().catch(e => console.error("gecko: tidy:", e)).finally(() => (busy = false));
    }
  }, EVERY);
}
