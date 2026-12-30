import assert from "node:assert/strict";

const POLL_MS = 50;
const WAIT_MS = 30_000;
const BOOT_MS = 60_000;
const SCREENSHOT_MS = 90_000;
const SYNC_MS = 60_000;
const MIN_COLORS = 16;
const LONG_PRESS_MS = 800;
const FERN_LONG_PRESS_MS = 500;
const SETTLE_MS = 500;
const STILL_MS = 100;

/** Fern in one browser page. Targets are found by the ids given to `ui::TestId::test_id`. */
export class FernPage {
  constructor(page, { touch }) {
    this.page = page;
    this.touch = touch;
    this.problems = [];
    this.syncMayFail = false;
    page.on("pageerror", (error) => this.problems.push(`page error: ${error.stack ?? error}`));
    page.on("crash", () => this.problems.push("the page crashed"));
    page.on("requestfailed", (request) => {
      // A redirect the app refused to follow is reported as a failure of the page it leads to.
      const asked = request.redirectedFrom() ?? request;
      this.noteFailure(asked.url(), `request failed: ${request.url()}`);
    });
    page.on("console", (message) => {
      if (message.type() === "error") this.noteFailure(message.location().url, `console: ${message.text()}`);
    });
  }

  /** The browser reports every failed request, also those a scenario brings about on purpose. */
  noteFailure(url, problem) {
    const { pathname } = new URL(url, this.page.url());
    // Chromium asks for the icon by itself on pages that don't name one.
    if (pathname === "/favicon.ico" || (this.syncMayFail && pathname === "/sync")) return;
    this.problems.push(problem);
  }

  async open(url) {
    await this.page.goto(url);
    await this.waitUntilStarted();
  }

  async reload() {
    await this.page.reload();
    await this.waitUntilStarted();
  }

  waitUntilStarted() {
    return this.waitUntil("Fern to start", async () => {
      assert.equal(await this.notice(), undefined);
      return this.page.evaluate(() => Boolean(window.__fernTest) && document.getElementById("boot").hidden);
    }, BOOT_MS);
  }

  /** What the page says in place of the app, if anything. */
  notice() {
    return this.page.evaluate(() => {
      const notice = document.getElementById("notice");
      return notice.hidden ? undefined : notice.innerText;
    });
  }

  /** Whether the tasks are saved in the browser, and how the last sync went. */
  status() {
    return this.page.evaluate(() => window.__fernTest.status());
  }

  waitUntilSaved() {
    return this.waitUntil("the tasks to be saved", async () => (await this.status()).saved);
  }

  waitUntilSynced() {
    return this.waitUntil("the tasks to be in sync", async () => {
      const { sync, unsent } = await this.status();
      return sync === "done" && !unsent;
    }, SYNC_MS);
  }

  /** What the last finished sync failed with. It stays while the app tries again. */
  waitForProblem(problem) {
    return this.waitUntil(`sync to fail with ${problem}`, async () => (await this.status()).problem === problem, SYNC_MS);
  }

  async fill(id, text) {
    await this.tap(id);
    if (this.touch) await this.waitUntil(`the keyboard to be in "${id}"`, () => this.isTypingIn(id));
    await this.press("ControlOrMeta+a");
    await (text ? this.type(text) : this.press("Delete"));
  }

  async isTypingIn(id) {
    const { visible } = await this.element(id);
    const field = await this.page.evaluate(() => {
      const active = document.activeElement;
      return active.classList.contains("text-field") && active.getBoundingClientRect().toJSON();
    });
    const middle = field && field.y + field.height / 2;
    return field && middle >= visible.y && middle < visible.y + visible.height;
  }

  /** Fills in the connection form and sends it. */
  async submitConnection({ token, passphrase }) {
    await this.fill("connect-token", token);
    await this.fill("connect-passphrase", passphrase ?? "");
    await this.tap("connect-submit");
  }

  async connect(connection) {
    await this.submitConnection(connection);
    await this.waitUntilGone("connect-submit");
    await this.waitUntilSynced();
  }

  isPhone() {
    return this.page.viewportSize().width < 600;
  }

  /** Opens a section by its id, such as "calendar", from the tabs, More or the sidebar. */
  async openSection(name) {
    const section = `section-${name}`;
    if (!this.isPhone()) return this.tap(section);
    await this.element("bottom-tab-more");
    const tab = `bottom-tab-${section}`;
    if ((await this.visibleIds()).includes(tab)) return this.tap(tab);
    await this.tap("bottom-tab-more");
    await this.tap(`more-${section}`);
  }

  async openSettings() {
    if (this.isPhone()) {
      await this.tap("bottom-tab-more");
      await this.tap("more-settings");
    } else {
      await this.tap("avatar");
      await this.tap("account-settings");
    }
    await this.element("settings-sync");
  }

  /** Asks for a sync the way the size of the screen offers it. */
  async syncNow() {
    if (!this.isPhone()) return this.tap("rail-sync");
    await this.tap("bottom-tab-more");
    await this.tap("more-sync");
    await this.tap("bottom-tab-section-tasks");
  }

  /** Adds tasks the way the size of the screen offers it. */
  async addTasks(...titles) {
    const phone = this.isPhone();
    await this.tap(phone ? "floating-add" : "quick-add-box");
    for (const title of titles) {
      await this.type(title);
      await this.press("Enter");
      await this.task(title);
    }
    if (phone) await this.press("Escape");
  }

  assertHealthy() {
    assert.deepEqual(this.problems, []);
  }

  async waitUntil(what, check, timeout = WAIT_MS) {
    const deadline = Date.now() + timeout;
    for (;;) {
      this.assertHealthy();
      const result = await check();
      if (result) return result;
      if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
      await this.page.waitForTimeout(POLL_MS);
    }
  }

  elements() {
    return this.page.evaluate(() => window.__fernTest.elements());
  }

  async visibleIds() {
    return (await this.elements()).map((element) => element.id);
  }

  snapshot() {
    return this.page.evaluate(() => window.__fernTest.snapshot());
  }

  /** Waits for the only visible element with this id and returns its `bounds` and `visible` part. */
  element(id) {
    return this.waitUntil(`"${id}" to be visible`, async () => {
      const matches = (await this.elements()).filter((element) => element.id === id);
      assert.ok(matches.length < 2, `"${id}" names ${matches.length} visible elements`);
      return matches[0];
    });
  }

  waitUntilGone(id) {
    return this.waitUntil(`"${id}" to go away`, async () => !(await this.visibleIds()).includes(id));
  }

  /** Waits until the element stops moving, as a sheet does that slides in. */
  async stillElement(id) {
    let before = await this.element(id);
    while (true) {
      await this.page.waitForTimeout(STILL_MS);
      // A slow machine may not have drawn anything new since.
      await this.page.evaluate(() => new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn))));
      const now = await this.element(id);
      if (now.visible.x === before.visible.x && now.visible.y === before.visible.y) return now;
      before = now;
    }
  }

  async tap(id) {
    const { visible } = await this.stillElement(id);
    const center = [visible.x + visible.width / 2, visible.y + visible.height / 2];
    if (!this.touch) return this.page.mouse.click(...center);
    // A frame can take seconds on a slow machine. Fern then takes a tap for a long press.
    const hadMenu = await this.shownMenu();
    while ((await this.touchAt(center)) >= FERN_LONG_PRESS_MS) {
      await this.page.waitForTimeout(SETTLE_MS);
      if (!hadMenu) await this.closeMenu();
    }
  }

  /** The menu a long press opens: a sheet on a phone, a popover on a larger screen. */
  async shownMenu() {
    return (await this.visibleIds()).find((id) => id === "bottom-sheet" || id === "context-menu");
  }

  /** Closes the menu a long press opened, which would take the next tap. */
  async closeMenu() {
    const above = [this.page.viewportSize().width / 2, 20];
    const corner = [1, 1];
    let menu;
    while ((menu = await this.shownMenu())) {
      await this.touchAt(menu === "bottom-sheet" ? above : corner);
      await this.page.waitForTimeout(SETTLE_MS);
    }
  }

  /** Taps above the sheet once, and again only when the page was too slow to take it for a tap. */
  async tapBesideSheet() {
    const above = [this.page.viewportSize().width / 2, 20];
    while ((await this.touchAt(above)) >= FERN_LONG_PRESS_MS) {
      await this.page.waitForTimeout(SETTLE_MS);
      if (!(await this.shownMenu())) return;
    }
  }

  /** Touches the screen for an instant, and returns how long that was for the page. */
  async touchAt([x, y]) {
    await this.page.evaluate(() => {
      const times = [];
      window.touched = new Promise((resolve) => {
        for (const name of ["pointerdown", "pointerup", "pointercancel"]) {
          window.addEventListener(name, () => {
            times.push(performance.now());
            if (times.length === 2) resolve(times[1] - times[0]);
          }, { capture: true, once: true });
        }
      });
    });
    const devtools = await this.page.context().newCDPSession(this.page);
    const touch = (type, touchPoints) => devtools.send("Input.dispatchTouchEvent", { type, touchPoints });
    await Promise.all([touch("touchStart", [{ x, y }]), touch("touchEnd", [])]);
    await devtools.detach();
    // The tap may have reloaded the page.
    return this.page.evaluate(() => window.touched).catch(() => 0);
  }

  /** Holds a finger on the element, or right-clicks it, to open its menu. */
  async openMenu(id) {
    const { visible } = await this.stillElement(id);
    const [x, y] = [visible.x + visible.width / 2, visible.y + visible.height / 2];
    if (!this.touch) return this.page.mouse.click(x, y, { button: "right" });
    const devtools = await this.page.context().newCDPSession(this.page);
    await devtools.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await this.page.waitForTimeout(LONG_PRESS_MS);
    await devtools.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await devtools.detach();
  }

  /** Drags a finger from one point to another. */
  async swipe([fromX, fromY], [toX, toY], steps = 12) {
    const devtools = await this.page.context().newCDPSession(this.page);
    const touch = (type, touchPoints) => devtools.send("Input.dispatchTouchEvent", { type, touchPoints });
    const pointAt = (step) => [{ x: fromX + ((toX - fromX) * step) / steps, y: fromY + ((toY - fromY) * step) / steps }];
    // Without a wait in between: on a slow machine the finger would seem to rest, and open a menu.
    // When a frame takes that long anyway, the finger is taken away and tries again.
    const start = async () => {
      await this.page.evaluate(() => {
        const timeOf = (name) =>
          new Promise((resolve) => {
            window.addEventListener(name, () => resolve(performance.now()), { capture: true, once: true });
          });
        window.rested = Promise.all([timeOf("pointerdown"), timeOf("pointermove")]).then(([down, moved]) => moved - down);
      });
      await Promise.all([touch("touchStart", pointAt(0)), touch("touchMove", pointAt(1))]);
      return this.page.evaluate(() => window.rested);
    };
    while ((await start()) >= FERN_LONG_PRESS_MS) {
      await touch("touchCancel", []);
      await this.page.waitForTimeout(SETTLE_MS);
    }
    for (let step = 2; step <= steps; step += 1) {
      await touch("touchMove", pointAt(step));
      await this.page.waitForTimeout(16);
    }
    await touch("touchEnd", []);
    await devtools.detach();
  }

  /** Emulated phones have no on-screen keyboard. The page learns of one through this viewport. */
  setKeyboardHeight(height) {
    return this.page.evaluate((covered) => {
      const left = document.documentElement.clientHeight - covered;
      Object.defineProperty(visualViewport, "height", { get: () => left, configurable: true });
      visualViewport.dispatchEvent(new Event("resize"));
    }, height);
  }

  /** Saves a screenshot. A canvas that never drew anything looks fine to every other check. */
  async screenshot(path) {
    const image = await this.page.screenshot({ path, timeout: SCREENSHOT_MS });
    const colors = await this.page.evaluate(async (encoded) => {
      const bytes = Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0));
      const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
      const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
      context.drawImage(bitmap, 0, 0);
      const pixels = context.getImageData(0, 0, bitmap.width, bitmap.height).data;
      return new Set(new Uint32Array(pixels.buffer)).size;
    }, image.toString("base64"));
    assert.ok(colors >= MIN_COLORS, `the screenshot has only ${colors} colors`);
  }

  type(text) {
    return this.page.keyboard.type(text, { delay: 10 });
  }

  press(key) {
    return this.page.keyboard.press(key);
  }

  /** Waits for a task in the store that `matches`, and returns it. */
  task(title, matches = () => true) {
    return this.waitUntil(`the task "${title}" in the store`, async () => {
      const { tasks } = await this.snapshot();
      return tasks.find((task) => task.title === title && matches(task));
    });
  }
}
