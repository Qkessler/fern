import assert from "node:assert/strict";

export const seeded = true;
export const sizes = ["phone"];

const EXISTING = "Prepare the quarterly review";
const ADDED = "Buy oat milk";
const KEYBOARD_HEIGHT = 336;

/** A finger's way through the Tasks screen: one pane at a time, sheets, long press, scrolling. */
export async function run({ fern, screenshot }) {
  const { height } = fern.page.viewportSize();
  const settle = () => fern.page.waitForTimeout(500);
  const shows = async (id) => (await fern.visibleIds()).includes(id);
  const { id } = await fern.task(EXISTING);
  const row = `task-row-${id}`;

  await fern.tap("floating-add");
  await fern.element("add-sheet");
  await fern.setKeyboardHeight(KEYBOARD_HEIGHT);
  await fern.waitUntilGone("bottom-tab-more");
  await fern.type(ADDED);
  await settle();
  const sheet = await fern.element("add-sheet");
  assert.ok(sheet.bounds.y + sheet.bounds.height <= height - KEYBOARD_HEIGHT, "the keyboard covers no part of the sheet");
  await screenshot("add");
  await fern.press("Enter");
  await fern.task(ADDED);
  await fern.press("Escape");
  await fern.waitUntilGone("add-sheet");
  await fern.setKeyboardHeight(0);
  await fern.element("bottom-tab-more");

  await fern.openMenu(row);
  await fern.element("bottom-sheet");
  assert.ok(!(await shows("pane-back")), "a long press doesn't also open the task");
  await settle();
  await screenshot("menu");
  await fern.page.touchscreen.tap(200, 20);
  await fern.waitUntilGone("bottom-sheet");

  await fern.tap(row);
  await fern.element("pane-back");
  await settle();
  await screenshot("details");
  await fern.tap("pane-back");
  await fern.waitUntilGone("pane-back");
  const added = await fern.task(ADDED);
  await fern.tap(`task-row-${added.id}`);
  await fern.tap("task-detail-due-date");
  await fern.element("bottom-sheet");
  await settle();
  await screenshot("date");
  const { dueDate } = added;
  const days = (await fern.elements()).filter((element) => element.id.startsWith("due-day-"));
  const other = days.map((day) => day.id.slice("due-day-".length)).find((day) => day > dueDate);
  await fern.tap(`due-day-${other}`);
  await fern.tap("due-popup-ok");
  await fern.task(ADDED, (task) => task.dueDate === other);
  await fern.waitUntilGone("bottom-sheet");

  await fern.tap("pane-back");
  await fern.waitUntilGone("pane-back");
  await fern.tap("todo-header-toggle-sidebar");
  await fern.element("lists-item-view-All");
  await settle();
  await screenshot("lists");
  await fern.tap("lists-item-view-All");
  await fern.waitUntilGone("lists-item-view-All");
  await fern.element("floating-add");
  await settle();
  const shown = (await fern.visibleIds()).filter((name) => name.startsWith("task-row-"));
  await fern.swipe([200, 600], [200, 200]);
  await fern.waitUntil("the list to scroll", async () => !(await shows(shown[0])));
  assert.ok(!(await shows("pane-back")), "scrolling opens no task");
  await settle();
  await screenshot("scrolled");
}
