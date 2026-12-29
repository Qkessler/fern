import { installClock, suspend } from "../clock.mjs";

export const seeded = true;
export const opensPage = true;
export const sizes = ["phone"];

const KEYBOARD_HEIGHT = 336;
const NAME = "Practice the piano";

/** Making a timer with the keyboard open, starting it, and picking something else to focus on. */
export async function run({ fern, screenshot, url }) {
  const { height } = fern.page.viewportSize();
  const settle = () => fern.page.waitForTimeout(500);
  await installClock(fern.page);
  await fern.open(url);
  await fern.openSection("pomodoro");
  await fern.tap("focus-page-pick");
  await fern.element("bottom-sheet");
  await settle();
  await screenshot("pick");
  await fern.page.touchscreen.tap(200, 20);
  await fern.waitUntilGone("bottom-sheet");

  await fern.tap("focus-page-white-noise");
  await settle();
  await fern.tap("focus-open-timers");
  await fern.tap("focus-add-timer");
  await fern.element("bottom-sheet");
  await fern.setKeyboardHeight(KEYBOARD_HEIGHT);
  await fern.type(NAME);
  await fern.waitUntil("Save to rise above the keyboard", async () => {
    const { visible } = await fern.element("timer-save");
    return visible.y + visible.height <= height - KEYBOARD_HEIGHT;
  });
  await settle();
  await screenshot("add");
  await fern.tap("timer-save");
  await fern.waitUntilGone("bottom-sheet");
  await fern.setKeyboardHeight(0);
  const timer = await fern.waitUntil("the timer in the store", async () => (
    (await fern.snapshot()).focusTimers.find(({ name }) => name === NAME)
  ));
  await settle();
  await screenshot("added");
  await fern.tap(`timer-${timer.id}`);
  await fern.element("focus-page-end");
  await settle();
  await screenshot("started");

  await suspend(fern.page, 10);
  await fern.tap("focus-page-end");
  await fern.tap("focus-finish-end");
  await fern.waitUntilGone("focus-page-end");
  await fern.tap("focus-open-records");
  await fern.tap("focus-add-record");
  await fern.element("bottom-sheet");
  await settle();
  await screenshot("add-record");
  await fern.page.touchscreen.tap(200, 20);
  await fern.waitUntilGone("bottom-sheet");

  await fern.tap("focus-record-more");
  await fern.tap("focus-batch");
  await settle();
  await screenshot("batch");
}
