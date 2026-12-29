import assert from "node:assert/strict";

export const seeded = true;

/** The clock before and after it knows a birthday, in both of its colour schemes. */
export async function run({ fern, screenshot }) {
  const phone = fern.isPhone();
  const show = async (label) => {
    await fern.page.waitForTimeout(500);
    await screenshot(label);
  };
  await fern.openSection("life-clock");
  await fern.element("life-clock-age");
  await show("no-birthday");
  await fern.tap("life-clock-age");
  await fern.element("life-clock-birth-year");
  for (const [part, value] of [["day", "17"], ["month", "4"], ["year", "1991"]]) {
    await fern.tap(`life-clock-birth-${part}`);
    await fern.type(value);
  }
  if (phone) {
    fern.setKeyboardHeight(336);
    await show("keyboard");
    fern.setKeyboardHeight(0);
  }
  await fern.waitUntil("the birthday to be saved", async () => (await fern.snapshot()).birthDate === "1991-04-17");
  await show("settings");
  const { bounds } = await fern.element("life-clock-palette-tabs");
  const themed = [bounds.x + bounds.width * 0.75, bounds.y + bounds.height / 2];
  await (fern.touch ? fern.page.touchscreen.tap(...themed) : fern.page.mouse.click(...themed));
  await close(fern, phone);
  await fern.tap("life-clock-quote");
  await show("theme");
  assert.equal((await fern.snapshot()).birthDate, "1991-04-17");
}

async function close(fern, phone) {
  if (phone) await fern.page.touchscreen.tap(200, 20);
  else await fern.press("Escape");
  await fern.waitUntilGone("life-clock-birth-year");
}
