import assert from "node:assert/strict";

export const seeded = true;
export const sizes = ["phone"];

/** What a browser's bars leave of an iPhone's screen, and what the keyboard takes of that. */
const PAGE = { width: 393, height: 650 };
const KEYBOARD_HEIGHT = 301;
const ADDED = "Water the plants";

/**
 * iOS slides the whole page up when its keyboard opens, even one that can't scroll. It then reports the
 * slide both as the page's scroll position and as the visible part's offset in the page.
 */
async function imitateSlides(fern) {
  await fern.page.addInitScript(() => {
    Object.defineProperty(VisualViewport.prototype, "offsetTop", { get: () => window.scrollY, configurable: true });
  });
  await fern.reload();
}

async function slideWithKeyboard(page, staysUp) {
  await page.evaluate(({ height, staysUp }) => {
    const room = document.createElement("div");
    room.style.cssText = `position: absolute; top: 100%; width: 1px; height: ${height}px`;
    document.body.append(room);
    document.documentElement.style.height = document.body.style.height = `${innerHeight}px`;
    document.body.style.overflow = "visible";
    // Fixed elements slide along on iOS, as they do in Chromium inside a transformed one.
    document.body.style.transform = "translateY(0)";
    const left = document.documentElement.clientHeight - height;
    Object.defineProperty(visualViewport, "height", { get: () => left, configurable: true });
    const scrollTo = window.scrollTo.bind(window);
    if (staysUp) window.scrollTo = () => {};
    visualViewport.dispatchEvent(new Event("resize"));
    scrollTo(0, height);
    visualViewport.dispatchEvent(new Event("scroll"));
  }, { height: KEYBOARD_HEIGHT, staysUp });
}

/** What is typed stays in sight above a phone's keyboard, also when the page was slid up for it. */
export async function run({ fern, screenshot }) {
  const { page } = fern;
  await page.setViewportSize(PAGE);
  await imitateSlides(fern);
  const visibleHeight = PAGE.height - KEYBOARD_HEIGHT;
  for (const staysUp of [false, true]) {
    if (staysUp) await fern.reload();
    await fern.tap("floating-add");
    await fern.element("add-sheet");
    await slideWithKeyboard(page, staysUp);
    await fern.type(ADDED);
    await page.waitForTimeout(1000);
    await screenshot(staysUp ? "stays-up" : "add");
    const field = await page.evaluate(() => {
      const { top, bottom } = document.activeElement.getBoundingClientRect();
      return { value: document.activeElement.value, top, bottom, scrollY };
    });
    assert.equal(field.value, ADDED);
    assert.equal(field.scrollY, staysUp ? KEYBOARD_HEIGHT : 0);
    assert.ok(field.top >= 0 && field.bottom <= visibleHeight, `the field is in sight: ${JSON.stringify(field)}`);
    const sheet = await fern.stillElement("add-sheet");
    const sheetBottom = sheet.bounds.y + sheet.bounds.height - field.scrollY;
    assert.ok(sheetBottom <= visibleHeight, "the keyboard covers no part of the sheet");
    const showsTabs = (await fern.visibleIds()).includes("bottom-tab-more");
    assert.ok(staysUp || !showsTabs, "the tabs make room for the keyboard");
    await fern.press("Enter");
    await fern.waitUntil("the field to be empty again", () => page.evaluate(() => document.activeElement.value === ""));
  }
}
