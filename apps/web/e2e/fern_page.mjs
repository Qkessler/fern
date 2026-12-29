import assert from "node:assert/strict";

const POLL_MS = 50;
const WAIT_MS = 10_000;
const BOOT_MS = 60_000;
const SCREENSHOT_MS = 90_000;
const MIN_COLORS = 16;

/** Fern in one browser page. Targets are found by the ids given to `ui::TestId::test_id`. */
export class FernPage {
  constructor(page, { touch }) {
    this.page = page;
    this.touch = touch;
    this.problems = [];
    page.on("pageerror", (error) => this.problems.push(`page error: ${error.stack ?? error}`));
    page.on("crash", () => this.problems.push("the page crashed"));
    page.on("requestfailed", (request) => this.problems.push(`request failed: ${request.url()}`));
    page.on("console", (message) => {
      if (message.type() === "error") this.problems.push(`console: ${message.text()}`);
    });
  }

  async open(url) {
    await this.page.goto(url);
    await this.waitUntil("Fern to start", async () => {
      assert.equal(await this.failure(), undefined);
      return this.page.evaluate(() => Boolean(window.__fernTest) && document.getElementById("boot").hidden);
    }, BOOT_MS);
  }

  /** The error the page shows in place of the app, if any. */
  failure() {
    return this.page.evaluate(() => {
      const failure = document.getElementById("failure");
      return failure.hidden ? undefined : failure.innerText;
    });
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

  async tap(id) {
    const { visible } = await this.element(id);
    const center = [visible.x + visible.width / 2, visible.y + visible.height / 2];
    await (this.touch ? this.page.touchscreen.tap(...center) : this.page.mouse.click(...center));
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
