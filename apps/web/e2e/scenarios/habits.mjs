import assert from "node:assert/strict";

export const seeded = true;

const SEEDED = "Read 20 pages";
const EDITED = "Read 30 pages";
const NEW = "Stretch for ten minutes after every long call";
const NOTE = "Two chapters on the train, then a few more pages in the evening. The book picks up once the second "
  + "story starts, so tomorrow it may well be forty pages instead of twenty.";
const KEYBOARD = 336;

const dayBefore = (count) => {
  const day = new Date();
  day.setDate(day.getDate() - count);
  return [day.getFullYear(), day.getMonth() + 1, day.getDate()].map((part) => String(part).padStart(2, "0")).join("-");
};

/** The list, a check-in, a new habit with a goal, its details, a log, an edit and an archived one. */
export async function run({ fern, screenshot }) {
  const phone = fern.isPhone();
  const today = dayBefore(0);
  const settle = () => fern.page.waitForTimeout(500);
  const shoot = async (label) => {
    await settle();
    await screenshot(label);
  };
  const habit = (name, matches = () => true) => fern.waitUntil(`the habit "${name}" in the store`, async () => (
    (await fern.snapshot()).habits.find((other) => other.name === name && matches(other))
  ));
  const on = (date) => ({ checkins }) => checkins.find((checkin) => checkin.date === date);
  const goBack = async () => {
    if (!phone) return;
    await fern.swipe([6, 420], [200, 420]);
    await fern.waitUntilGone("habit-back");
  };
  const withKeyboard = async (label) => {
    if (!phone) return;
    await fern.setKeyboardHeight(KEYBOARD);
    await shoot(label);
    await fern.setKeyboardHeight(0);
    await settle();
  };

  await fern.openSection("habits");
  const seeded = await habit(SEEDED);
  await fern.element(`habit-row-${seeded.id}`);
  await shoot("list");

  // Checking in leaves the list where it is.
  const wasDone = Boolean(on(today)(seeded)?.done);
  await fern.tap(`checkin-${seeded.id}-${today}`);
  await habit(SEEDED, (changed) => Boolean(on(today)(changed)?.done) !== wasDone);
  assert.ok(!(await fern.visibleIds()).includes("habit-back"));

  const yesterday = dayBefore(1);
  await fern.tap(`habit-day-${yesterday}`);
  await fern.element("habit-date-chip-clear");
  await shoot("day");
  await fern.tap("habit-date-chip-clear");
  await fern.waitUntilGone("habit-date-chip-clear");

  // A new habit with a daily amount.
  await fern.tap(phone ? "habit-floating-add" : "habit-add");
  await fern.element("habit-edit-name");
  await settle();
  await fern.type(NEW);
  await withKeyboard("create-keyboard");
  await shoot("create");
  await fern.tap("habit-edit-icon");
  await fern.element("icon-color-3");
  await shoot("icon");
  await fern.tap("icon-color-3");
  await fern.tap("icon-emoji-3");
  await fern.waitUntilGone("icon-color-3");
  await fern.tap("habit-edit-freq");
  await fern.element("freq-tab-1");
  await shoot("frequency");
  await fern.press("Escape");
  await fern.waitUntilGone("freq-tab-1");
  await fern.tap("habit-edit-goal");
  await fern.tap("goal-opt-amount");
  await fern.tap("goal-mode-1");
  await fern.fill("habit-goal-amount", "8");
  await fern.fill("habit-goal-unit", "minutes");
  await withKeyboard("goal-keyboard");
  await shoot("goal");
  await fern.press("Enter");
  await fern.waitUntilGone("habit-goal-amount");
  await fern.tap("habit-rem-add");
  await shoot("reminder");
  await fern.press("Escape");
  await settle();
  await fern.tap("habit-edit-save");
  await fern.waitUntilGone("habit-edit-save");
  const created = await habit(NEW);
  assert.deepEqual(created.goal, { amount: 8, unit: "minutes" });
  await fern.element(`habit-row-${created.id}`);
  await shoot("created");

  // Its details, with part of the amount.
  await fern.tap(`habit-row-${created.id}`);
  if (phone) await fern.element("habit-back");
  await fern.tap("habit-checkin-today");
  await fern.element("habit-amount");
  await withKeyboard("amount-keyboard");
  await fern.fill("habit-amount", "5");
  await shoot("amount");
  await fern.tap("habit-amount-save");
  const partly = await habit(NEW, on(today));
  assert.equal(on(today)(partly).amount, 5);
  assert.equal(on(today)(partly).done, false);
  await shoot("goal-details");
  await goBack();

  // A note and a mood for a day in the calendar.
  await fern.tap(`habit-row-${seeded.id}`);
  await shoot("details");
  await fern.tap("habit-month-prev");
  await fern.element("habit-month-today");
  await fern.tap("habit-month-today");
  await fern.waitUntilGone("habit-month-today");
  await fern.openMenu(`detail-day-${today}`);
  await fern.element("day-ctx-log");
  await shoot("day-menu");
  await fern.tap("day-ctx-log");
  await fern.tap("log-mood-50");
  await fern.tap("habit-log-note");
  await fern.type(NOTE);
  await withKeyboard("log-keyboard");
  await shoot("log");
  await fern.tap("habit-log-save");
  await habit(SEEDED, (changed) => on(today)(changed)?.note === NOTE && on(today)(changed).mood === 50);
  await shoot("logged");
  await fern.tap("habit-detail-more");
  await fern.element("habit-archive-entry");
  await shoot("menu");
  await fern.tap("habit-edit-entry");
  await fern.element("habit-edit-name");
  await settle();
  await fern.fill("habit-edit-name", EDITED);
  await fern.tap("habit-edit-save");
  await habit(EDITED);
  await fern.waitUntilGone("habit-edit-save");
  if (fern.touch) {
    await goBack();
    await fern.openMenu(`habit-row-${created.id}`);
    await fern.element("habit-move-up");
    await shoot("habit-menu");
    await fern.tap("habit-move-up");
    await fern.waitUntil("the habit to move up", async () => (await fern.snapshot()).habits.at(-2).id === created.id);
    await fern.press("Escape");
    await fern.waitUntilGone("habit-move-up");
    await fern.tap(`habit-row-${seeded.id}`);
  }
  await fern.tap("habit-detail-more");
  await fern.tap("habit-archive-entry");
  await habit(EDITED, (changed) => changed.archived);
  await fern.waitUntilGone(`habit-row-${seeded.id}`);

  await fern.tap("habit-title");
  await fern.tap("habits-archived");
  await fern.element(`habit-row-${seeded.id}`);
  await shoot("archived");
  if (phone) await fern.swipe([6, 420], [200, 420]);
  else {
    await fern.tap("habit-title");
    await fern.tap("habits-active");
  }
  await fern.element(`habit-row-${created.id}`);

  await fern.waitUntilSaved();
  const before = await fern.snapshot();
  await fern.reload();
  assert.deepEqual((await fern.snapshot()).habits, before.habits);
}
