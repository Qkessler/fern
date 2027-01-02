import init from "./fern_web.js";
import "./audio.js";
import "./keyboard_slide.js";
import { start as startTextFields } from "./native_fields.js";
import { pageText } from "./page_text.js";
import { becomeOnlyTab } from "./single_tab.js";
import { load } from "./storage.js";
import "./webgl_waits.js";

const boot = document.getElementById("boot");
const notice = document.getElementById("notice");
const text = pageText(navigator.languages);
let failed = false;
let left = false;

window.addEventListener("pagehide", (event) => {
  left = !event.persisted;
});
// A page the browser kept for "back" gave its lock up, so another tab may have edited since.
window.addEventListener("pageshow", (event) => {
  if (event.persisted) location.reload();
});

function show(title, details, button) {
  notice.querySelector("h1").textContent = title;
  notice.querySelector("p").textContent = details;
  notice.querySelector("button").textContent = button ?? "";
  notice.querySelector("button").hidden = !button;
  boot.hidden = true;
  notice.hidden = false;
}

window.__fernPage = {
  ready() {
    boot.hidden = true;
  },
  failed(details) {
    console.error(details);
    if (failed) return;
    failed = true;
    show(text.failed, details, text.reload);
  },
  /** Calls `wake` when the user comes back to the page and when the connection does. */
  onWake(wake) {
    window.addEventListener("online", wake);
    window.addEventListener("focus", wake);
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden) wake();
    });
  },
  isLeft: () => left,
  // Loading the page again is what sends an expired login to its login page, and back.
  signIn() {
    location.reload();
  },
  startTextFields,
  hasTouch: () => matchMedia("(pointer: coarse)").matches,
};

notice.querySelector("button").addEventListener("click", () => location.reload());

// GPUI reports missing WebGPU and WebGL2 support only by adding a paragraph to the page.
new MutationObserver((changes, observer) => {
  for (const node of changes.flatMap((change) => [...change.addedNodes])) {
    if (node.nodeName === "P") {
      observer.disconnect();
      node.remove();
      window.__fernPage.failed(node.textContent);
    }
  }
}).observe(document.body, { childList: true });

async function start() {
  await becomeOnlyTab(() => show(text.openElsewhere, text.closeOther));
  notice.hidden = true;
  boot.hidden = false;
  // Without this the browser may delete the tasks when the device runs low on space.
  navigator.storage.persist().catch(console.warn);
  await load();
  await init();
}

start().catch((error) => window.__fernPage.failed(String(error)));
