import assert from "node:assert/strict";

export const seeded = true;
export const locale = "de-DE";
export const sizes = ["phone", "tablet"];
export const themes = ["light"];

const TITLE = "Book a dentist appointment";
const KEYBOARD_HEIGHT = 336;

/** What a mouse learns from a tooltip or by scrolling is on screen for a finger. */
export async function run({ fern, screenshot }) {
  const { height } = fern.page.viewportSize();
  const settle = () => fern.page.waitForTimeout(500);
  const { id, dueDate: overdue } = await fern.task(TITLE);

  if (!fern.isPhone()) await fern.tap("lists-item-view-Heute");
  await fern.openMenu(`task-row-${id}`);
  await fern.element("task-menu-date-1");
  await settle();
  await screenshot("menu");
  await fern.tap("task-menu-date-0");
  await fern.waitUntilGone("task-menu-date-1");
  await fern.task(TITLE, (task) => task.dueDate > overdue);

  await fern.tap(`task-row-${id}`);
  await fern.tap("task-detail-due-date");
  const day = await fern.element("due-tomorrow");
  assert.ok(day.bounds.height > 44, "there is room for the words");
  await settle();
  await screenshot("date");
  await fern.tap("due-popup-ok");
  await fern.waitUntilGone("due-popup-ok");

  if (!fern.isPhone()) return;
  await fern.tap("pane-back");
  await fern.waitUntilGone("pane-back");
  await fern.tap("floating-add");
  await fern.tap("add-date");
  await fern.element("add-date-tomorrow");
  await settle();
  await screenshot("add-date");
  await fern.press("Escape");
  await fern.reload();

  await fern.tap("todo-header-toggle-sidebar");
  await fern.tap("add-list");
  await fern.element("list-dialog-type");
  await fern.setKeyboardHeight(KEYBOARD_HEIGHT);
  await settle();
  await screenshot("add-list");
  const { bounds, visible } = await fern.element("list-dialog-type");
  assert.deepEqual(visible, bounds, "the kind of project is not cut off");
  assert.ok(bounds.y + bounds.height <= height - KEYBOARD_HEIGHT);
}
