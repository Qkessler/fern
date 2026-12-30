import assert from "node:assert/strict";

export const seeded = true;
export const sizes = ["phone"];

const KEYBOARD_HEIGHT = 336;
const ADDED = "Buy oat milk";

/** Planning a day with a finger: creating, moving and editing without dragging anything. */
export async function run({ fern, screenshot }) {
  const { height } = fern.page.viewportSize();
  const settle = () => fern.page.waitForTimeout(600);
  const closeSheet = async () => {
    await fern.tapBesideSheet();
    await fern.waitUntilGone("bottom-sheet");
  };
  const show = async (view) => {
    await fern.tap("calendar-mode-button");
    await settle();
    if (view === "month") await screenshot("views");
    await fern.tap(`calendar-mode-${view}`);
    await fern.waitUntilGone("bottom-sheet");
    await settle();
  };
  const dayAfter = (day, days) => {
    const date = new Date(`${day}T12:00:00Z`);
    date.setUTCDate(date.getUTCDate() + days);
    return date.toISOString().slice(0, 10);
  };

  await fern.openSection("calendar");
  await settle();
  const headings = (await fern.visibleIds()).filter((id) => id.startsWith("calendar-heading-"));
  const today = headings[0].slice("calendar-heading-".length);

  await fern.tap("calendar-month-title");
  await fern.element("calendar-day-picker");
  await settle();
  await screenshot("picker");
  await fern.tap("calendar-pick-month");
  await settle();
  await screenshot("months");
  await closeSheet();

  await fern.tap("calendar-floating-add");
  await fern.element("calendar-task-editor-add");
  await fern.setKeyboardHeight(KEYBOARD_HEIGHT);
  await fern.type(ADDED);
  await settle();
  const button = await fern.stillElement("calendar-task-editor-add");
  assert.ok(button.bounds.y + button.bounds.height <= height - KEYBOARD_HEIGHT, "the keyboard covers no part of the sheet");
  await screenshot("add");
  await fern.tap("calendar-task-editor-add");
  await fern.setKeyboardHeight(0);
  const added = await fern.task(ADDED, (task) => task.dueDate === today);
  await fern.waitUntilGone("bottom-sheet");

  await fern.tap(`calendar-row-${today}-${added.id}`);
  await fern.element("calendar-task-card");
  await settle();
  await screenshot("task");
  await fern.tap("task-detail-due-date");
  await settle();
  await screenshot("date");
  const days = (await fern.visibleIds()).filter((id) => id.startsWith("due-day-")).map((id) => id.slice("due-day-".length));
  const other = days.find((day) => day > today) ?? days.at(-1);
  await fern.tap(`due-day-${other}`);
  await fern.tap("due-popup-ok");
  await fern.task(ADDED, (task) => task.dueDate === other);
  await fern.waitUntilGone("due-popup-ok");
  await closeSheet();

  await fern.tap("calendar-more-button");
  await settle();
  await screenshot("more");
  await fern.tap("calendar-filters");
  await settle();
  await screenshot("filters");
  await closeSheet();
  await fern.tap("calendar-more-button");
  await fern.tap("calendar-arrange");
  await settle();
  await screenshot("arrange");
  await closeSheet();
  await fern.tap("calendar-more-button");
  await fern.tap("calendar-view-options");
  await settle();
  await screenshot("options");
  await fern.press("Escape");

  await show("month");
  await fern.swipe([300, 300], [100, 300]);
  await fern.element("calendar-today");
  await fern.waitUntilGone(`calendar-heading-${today}`);
  await fern.tap("calendar-today");
  await fern.element(`calendar-heading-${today}`);
  await fern.waitUntilGone("calendar-today");

  const tomorrow = dayAfter(today, 1);
  await fern.tap(`calendar-day-${tomorrow}`);
  await fern.element(`calendar-heading-${tomorrow}`);
  await fern.tap("calendar-today");

  await show("week");
  await fern.tap(`calendar-day-header-${today}`);
  await fern.element(`calendar-strip-${today}`);
  await settle();
  await fern.swipe([6, 500], [220, 500]);
  await fern.element(`calendar-day-header-${today}`);

  await show("day");
  await fern.page.touchscreen.tap(220, 520);
  await fern.element("calendar-task-editor-add");
  await fern.type("Call the bank");
  await settle();
  await screenshot("hour");
  await fern.tap("calendar-task-editor-add");
  const call = await fern.task("Call the bank", (task) => task.dueDate === today && Boolean(task.dueTime));
  await fern.waitUntilGone("bottom-sheet");
  await settle();
  await fern.openMenu(`calendar-task-${call.id}`);
  await fern.element("bottom-sheet");
  await settle();
  await screenshot("menu");
  await fern.tap("task-menu-date-1");
  await fern.task("Call the bank", (task) => task.dueDate === tomorrow && task.dueTime === call.dueTime);
}
