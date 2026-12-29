import assert from "node:assert/strict";

export const seeded = true;

const TRIP = "Lisbon";

/** Adding, changing, archiving and deleting a countdown, at every size. */
export async function run({ fern, screenshot }) {
  const phone = fern.isPhone();
  const settle = () => fern.page.waitForTimeout(500);
  const show = async (label) => {
    await settle();
    await screenshot(label);
  };
  const countdown = async (name, matches = () => true) => {
    const found = await fern.waitUntil(`the countdown ${name}`, async () => (
      (await fern.snapshot()).countdowns.find((each) => each.name === name && matches(each))
    ));
    return found;
  };
  await fern.openSection("countdown");
  const trip = await countdown(TRIP);
  await fern.element(`countdown-card-${trip.id}`);
  await show("cards");

  await fern.tap(phone ? "countdown-floating-add" : "countdown-add");
  await fern.element("countdown-add-birthday");
  await show("kinds");
  await fern.tap("countdown-add-birthday");
  await fern.element("countdown-save");
  await fern.type("Grandma's birthday");
  if (phone) {
    fern.setKeyboardHeight(336);
    await show("keyboard");
    fern.setKeyboardHeight(0);
  }
  await fern.tap("countdown-date-popup-trigger");
  await show("date");
  await closeTop(fern, phone);
  await fern.tap("countdown-row-Repeat");
  await show("repeat");
  await fern.tap("countdown-repeat-Yearly");
  await fern.tap("countdown-icon");
  await show("icon");
  await closeTop(fern, phone);
  await show("form");
  await fern.tap("countdown-save");
  await fern.waitUntilGone("countdown-save");
  const birthday = await countdown("Grandma's birthday");
  assert.equal(birthday.kind, "birthday");

  await fern.openMenu(`countdown-card-${trip.id}`);
  await fern.element("countdown-edit");
  await show("menu");
  await fern.tap("countdown-edit");
  await fern.element("countdown-save");
  await show("edit");
  await fern.tap("countdown-date-month-toggle");
  await fern.element("countdown-date-options");
  await show("months");
  await closeTop(fern, phone);
  await fern.tap("countdown-row-Type");
  await fern.tap("countdown-kind-anniversary");
  await fern.tap("countdown-save");
  await fern.waitUntilGone("countdown-save");
  await countdown(TRIP, (each) => each.kind === "anniversary");

  await fern.openMenu(`countdown-card-${trip.id}`);
  await fern.tap("countdown-archive");
  await countdown(TRIP, (each) => each.archived);
  await fern.waitUntilGone(`countdown-card-${trip.id}`);
  await fern.tap("countdown-title");
  await fern.tap("countdowns-archived");
  await fern.element(`countdown-card-${trip.id}`);
  await show("archived");
  await fern.openMenu(`countdown-card-${trip.id}`);
  await fern.tap("countdown-delete");
  await show("delete");
  await fern.tap("confirm-dialog-confirm");
  await fern.waitUntil("the countdown to be gone", async () => (
    !(await fern.snapshot()).countdowns.some((each) => each.id === trip.id)
  ));
}

async function closeTop(fern, phone) {
  await fern.page.waitForTimeout(400);
  if (phone) await fern.page.touchscreen.tap(200, 20);
  else await fern.press("Escape");
  await fern.page.waitForTimeout(400);
}
