import init from "./fern_web.js";
import "./audio.js";
import { failureText } from "./failure_text.js";

const boot = document.getElementById("boot");
const failure = document.getElementById("failure");

window.__fernPage = {
  ready() {
    boot.hidden = true;
  },
  failed(details) {
    if (!failure.hidden) return;
    const { title, reload } = failureText(navigator.languages);
    failure.querySelector("h1").textContent = title;
    failure.querySelector("p").textContent = details;
    failure.querySelector("button").textContent = reload;
    boot.hidden = true;
    failure.hidden = false;
  },
};

failure.querySelector("button").addEventListener("click", () => location.reload());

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

init().catch((error) => {
  window.__fernPage.failed(String(error));
  throw error;
});
