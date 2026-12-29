import assert from "node:assert/strict";

export const seeded = true;
export const sizes = ["phone"];

const KEYBOARD_HEIGHT = 336;
const TASK = "Prepare the quarterly review";

/** The field with the keyboard, and the real fields on the page. */
function fieldState(fern) {
  return fern.page.evaluate(() => {
    const active = document.activeElement;
    const describe = (field) => {
      const { x, y, width, height } = field.getBoundingClientRect();
      return { type: field.type, placeholder: field.placeholder, value: field.value, x, y, width, height };
    };
    const typing = active.classList.contains("text-field");
    return {
      active: typing ? { ...describe(active), selection: [active.selectionStart, active.selectionEnd] } : undefined,
      fields: [...document.querySelectorAll(".text-field")].map(describe),
    };
  });
}

/** iOS opens the keyboard only for a field that takes the focus while the page handles the finger. */
async function recordFocusEvents(page) {
  await page.evaluate(() => {
    const { focus } = HTMLElement.prototype;
    window.focusEvents = [];
    HTMLElement.prototype.focus = function recordedFocus(...options) {
      // Only set while an event is being dispatched, so not in a later frame or timer.
      if (this.classList.contains("text-field")) window.focusEvents.push(window.event?.type ?? "none");
      return focus.apply(this, options);
    };
  });
  return () => page.evaluate(() => window.focusEvents.splice(0));
}

/** Text boxes are the browser's own while a finger uses them, and stay in step with Fern's. */
export async function run({ fern, screenshot }) {
  const { page } = fern;
  const active = async () => (await fieldState(fern)).active;
  const until = (what, check) => fern.waitUntil(what, async () => check(await fieldState(fern)));
  const devtools = await page.context().newCDPSession(page);
  const { id } = await fern.task(TASK);

  const takeFocusEvents = await recordFocusEvents(page);
  await fern.tap("floating-add");
  await until("the add field to be ready", ({ active: field }) => field?.placeholder.includes("Inbox"));
  assert.equal((await takeFocusEvents())[0], "pointerup", "the add button focuses its field inside the tap");
  for (const text of ["g", "ぎゅ", "牛乳"]) {
    await devtools.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
  }
  await devtools.send("Input.insertText", { text: "牛乳" });
  await fern.type(" tomorrow");
  await page.waitForTimeout(500);
  await screenshot("composed");
  assert.equal((await active()).value, "牛乳 tomorrow");
  await fern.press("Enter");
  await fern.task("牛乳");
  await until("the field to be empty again", ({ active: field }) => field?.value === "");
  await fern.type("Buy oat milk and wallpaper for the hallway tomorrow");
  // The recognised date takes part of the field's width.
  await fern.waitUntil("the end of the text to stay in sight", () => page.evaluate(() => {
    const { scrollLeft, clientWidth, scrollWidth } = document.activeElement;
    const field = document.activeElement.getBoundingClientRect();
    return field.right < innerWidth - 60 && scrollLeft + clientWidth >= scrollWidth - 1;
  }));
  await fern.press("ControlOrMeta+a");
  await fern.press("Delete");
  await fern.press("Escape");
  await until("the keyboard to close", ({ active: field, fields }) => !field && fields.length === 0);

  await fern.tap(`task-row-${id}`);
  await fern.element("pane-back");
  await page.waitForTimeout(1000);
  assert.equal(await active(), undefined, "opening a task doesn't open the keyboard");
  const { fields } = await fieldState(fern);
  const title = fields.find((field) => field.value === TASK);
  // Above the text, but still what a finger means by it.
  await page.touchscreen.tap(title.x + 70, title.y + 12);
  const tapped = await until("the title to be edited", ({ active: field }) => field?.value === TASK && field);
  const [caret] = tapped.selection;
  assert.ok(caret > 0 && caret < TASK.length, `the caret is where the finger was, not at ${caret}`);
  await fern.type("!");
  await page.waitForTimeout(500);
  await screenshot("title");
  await fern.task(`${TASK.slice(0, caret)}!${TASK.slice(caret)}`);
  await fern.press("Backspace");
  await fern.task(TASK);

  await fern.setKeyboardHeight(KEYBOARD_HEIGHT);
  const field = await active();
  const across = field.x + field.width / 2;
  await fern.swipe([across, field.y + field.height / 2], [across, 40]);
  await until("the title to scroll away", ({ active: scrolled }) => scrolled?.y < field.y - 50);
  await fern.swipe([across, 300], [across, 460]);
  await until("the title to come back", ({ active: scrolled }) => scrolled?.y === field.y);
  assert.deepEqual((await active()).selection, [caret, caret]);
  await fern.setKeyboardHeight(0);

  await fern.tap("task-detail-due-date");
  await fern.element("bottom-sheet");
  await until("no field to be left under the sheet", (state) => !state.fields.some((field) => field.value === TASK));
  await page.touchscreen.tap(200, 20);
  await fern.waitUntilGone("bottom-sheet");

  await page.touchscreen.tap(200, 211);
  const notes = await until("the notes to be edited", ({ active: field }) => field?.value.startsWith("Keep") && field);
  assert.ok(notes.selection[0] < notes.value.length, "the notes' caret is where the finger was");
  await page.waitForTimeout(500);
  await screenshot("notes");
  await devtools.detach();

  await fern.tap("pane-back");
  await until("the keyboard to close", ({ active: field }) => !field);
  await fern.tap("bottom-tab-more");
  await takeFocusEvents();
  await fern.tap("more-search");
  await until("search to be ready to type in", ({ active: field }) => field?.value === "");
  assert.equal((await takeFocusEvents())[0], "pointerup", "search focuses its field inside the tap");
  await fern.type("quarterly");
  await page.waitForTimeout(1000);
  assert.equal((await active()).value, "quarterly");
  await screenshot("search");
}
