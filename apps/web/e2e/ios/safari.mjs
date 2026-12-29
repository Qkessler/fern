import { execFile, spawn } from "node:child_process";
import { openSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const APPIUM_PORT = 4723;
const APPIUM = `http://127.0.0.1:${APPIUM_PORT}`;
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";
const WAIT_MS = 20_000;

async function request(method, path, body) {
  const answer = await fetch(`${APPIUM}${path}`, {
    method,
    headers: { "content-type": "application/json" },
    body: body && JSON.stringify(body),
  });
  const { value } = await answer.json();
  if (!answer.ok) throw new Error(`${method} ${path}: ${value.error}: ${value.message}`);
  return value;
}

/** Starts Appium for this machine only. */
export async function startAppium(logPath) {
  const log = openSync(logPath, "w");
  const appium = spawn("appium", ["--address", "127.0.0.1", "--port", String(APPIUM_PORT), "--log-no-colors"], {
    stdio: ["ignore", log, log],
  });
  for (let attempt = 0; attempt < 120; attempt += 1) {
    if (await fetch(`${APPIUM}/status`).then((answer) => answer.ok, () => false)) return () => appium.kill();
    await delay(500);
  }
  appium.kill();
  throw new Error("Appium didn't start");
}

/** Fern in Mobile Safari, driven by touches that go through iOS, not through the page. */
export class Safari {
  static async open({ site, device, wda }) {
    const { sessionId } = await request("POST", "/session", {
      capabilities: {
        alwaysMatch: {
          platformName: "iOS",
          "appium:bundleId": "com.apple.mobilesafari",
          "appium:automationName": "XCUITest",
          "appium:udid": device,
          "appium:usePreinstalledWDA": true,
          "appium:prebuiltWDAPath": wda,
          "appium:isHeadless": true,
          "appium:connectHardwareKeyboard": false,
          "appium:forceSimulatorSoftwareKeyboardPresence": true,
          "appium:wdaLaunchTimeout": 240_000,
          "appium:simulatorStartupTimeout": 480_000,
          "appium:newCommandTimeout": 600,
        },
      },
    });
    const safari = new Safari();
    safari.session = `/session/${sessionId}`;
    safari.site = site;
    // A simulator that has just started can take minutes to open its first page.
    await safari.waitUntil("Safari to open the page", () => (
      promisify(execFile)("xcrun", ["simctl", "openurl", device, site.url]).then(() => true, () => false)
    ), 300_000);
    return safari;
  }

  call(method, path, body) {
    return request(method, `${this.session}${path}`, body);
  }

  run(script) {
    return this.site.run(script);
  }

  async waitUntil(what, check, timeout = WAIT_MS) {
    const deadline = Date.now() + timeout;
    for (;;) {
      const result = await check();
      if (result) return result;
      if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
      await delay(200);
    }
  }

  async native(using, value) {
    const found = await this.call("POST", "/elements", { using, value });
    return found.map((element) => element[ELEMENT]);
  }

  rect(element) {
    return this.call("GET", `/element/${element}/rect`);
  }

  async screenshot(path) {
    await writeFile(path, Buffer.from(await this.call("GET", "/screenshot"), "base64"));
  }

  /** Closes the tip that a new Safari shows over the page. */
  async closeTip() {
    const [close] = await this.native("-ios predicate string", "type == 'XCUIElementTypeButton' AND label IN {'Close', 'close', 'Dismiss'}");
    if (close) await this.call("POST", `/element/${close}/click`);
    return Boolean(close);
  }

  /** Learns where the page is on the screen by touching it. */
  async findPage() {
    await this.run("addEventListener('pointerdown', ({ clientX, clientY }) => { window.touchedAt = [clientX, clientY]; }, true)");
    const [x, y] = [200, 180];
    const [clientX, clientY] = await this.waitUntil("the page to be touched", async () => {
      await this.tapAt({ x, y });
      await delay(1000);
      return this.run("return window.touchedAt ?? null");
    }, 60_000);
    this.origin = { x: x - clientX, y: y - clientY };
    return this.origin;
  }

  /** A point of the page on the screen. */
  async onScreen(x, y) {
    const viewport = await this.run("return { x: visualViewport.offsetLeft, y: visualViewport.offsetTop }");
    return { x: Math.round(this.origin.x + x - viewport.x), y: Math.round(this.origin.y + y - viewport.y) };
  }

  async elements() {
    return this.run("return window.__fernTest.elements()");
  }

  element(id) {
    return this.waitUntil(`"${id}"`, async () => (await this.elements()).find((element) => element.id === id));
  }

  /** The point on the screen at a fraction of the element's width and height. */
  async pointIn(id, across = 0.5, down = 0.5) {
    const { visible } = await this.element(id);
    return this.onScreen(visible.x + visible.width * across, visible.y + visible.height * down);
  }

  async touch(...steps) {
    await this.call("POST", "/actions", {
      actions: [{ type: "pointer", id: "finger", parameters: { pointerType: "touch" }, actions: steps }],
    });
  }

  tapAt(point, times = 1) {
    const move = { type: "pointerMove", duration: 0, ...point };
    const tap = [{ type: "pointerDown", button: 0 }, { type: "pause", duration: 60 }, { type: "pointerUp", button: 0 }];
    return this.touch(move, ...Array.from({ length: times }, () => [...tap, { type: "pause", duration: 80 }]).flat());
  }

  async tap(id, across, down) {
    await this.tapAt(await this.pointIn(id, across, down));
  }

  hold(point, duration = 1200) {
    return this.touch(
      { type: "pointerMove", duration: 0, ...point },
      { type: "pointerDown", button: 0 },
      { type: "pause", duration },
      { type: "pointerUp", button: 0 },
    );
  }

  swipe(from, to, duration = 300) {
    return this.touch(
      { type: "pointerMove", duration: 0, ...from },
      { type: "pointerDown", button: 0 },
      { type: "pointerMove", duration, ...to },
      { type: "pointerUp", button: 0 },
    );
  }

  /** The visible software keyboard's rectangle on the screen, if there is one. */
  async keyboard() {
    const [keyboard] = await this.native("class name", "XCUIElementTypeKeyboard");
    return keyboard && this.rect(keyboard);
  }

  waitForKeyboard() {
    return this.waitUntil("the software keyboard", () => this.keyboard());
  }

  /** Taps the check mark over the keyboard. */
  async closeKeyboard() {
    const { y, width } = await this.waitForKeyboard();
    await this.tapAt({ x: Math.round(width * 0.9), y: Math.round(y - 50) });
    await this.waitUntil("the keyboard to close", async () => !(await this.keyboard()));
    await delay(1000);
  }

  /** Presses keys of the software keyboard. */
  async type(text) {
    await this.call("POST", "/execute/sync", { script: "mobile: keys", args: [{ keys: [...text] }] });
  }

  async pressKey(...names) {
    for (const name of names) {
      const [key] = await this.native(
        "-ios predicate string",
        `(type == "XCUIElementTypeKey" OR type == "XCUIElementTypeButton") AND name ==[c] "${name}" AND visible == 1`,
      );
      if (!key) throw new Error(`no "${name}" key`);
      await this.call("POST", `/element/${key}/click`, {});
    }
  }

  /** An entry of iOS's own edit menu. */
  async menuItem(name) {
    const [item] = await this.native("-ios predicate string", `name == "${name}" AND type != "XCUIElementTypeKey" AND visible == 1`);
    return item;
  }

  async click(element) {
    await this.call("POST", `/element/${element}/click`, {});
  }

  async setPasteboard(text) {
    await this.call("POST", "/appium/device/set_clipboard", {
      content: Buffer.from(text).toString("base64"),
      contentType: "plaintext",
    });
  }

  close() {
    return this.call("DELETE", "");
  }
}
