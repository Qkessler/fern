import assert from "node:assert/strict";

export const seeded = true;

const WEEK_GOAL = "Finish the onboarding guide";
const YEAR_GOAL = "Run a half marathon";
const NEW_GOAL = "Plant a cherry tree";

/** Looking at the periods, adding to one, and moving a goal without dragging it, at every size. */
export async function run({ fern, screenshot }) {
  const phone = fern.isPhone();
  const show = async (label) => {
    await fern.page.waitForTimeout(500);
    await screenshot(label);
  };
  const { id, horizon } = await fern.task(WEEK_GOAL);
  const { horizon: year } = await fern.task(YEAR_GOAL);
  await fern.openSection("horizons");
  if (!phone) {
    await show("overview");
    await fern.tap("horizons-tab-weeks");
    await fern.element(`horizons-task-${id}`);
    await show("weeks");
    await fern.tap("horizons-pager-next");
    await fern.tap("horizons-tab-horizons");
    await fern.tap(`horizons-task-${id}`);
    await fern.element("horizons-drawer");
    await show("details");
    await fern.tap("horizons-chip-year");
    await fern.task(WEEK_GOAL, (task) => task.horizon === year);
    await fern.tap("horizons-drawer-close");
    await fern.tap("horizons-btn-filter");
    await show("filter");
    return;
  }

  await fern.element("horizons-period");
  await show("today");
  await fern.tap("horizons-chip-week");
  await fern.element(`horizons-task-${id}`);
  await show("week");

  await fern.tap("horizons-floating-add");
  await fern.element("horizons-add-submit");
  await fern.type(NEW_GOAL);
  fern.setKeyboardHeight(336);
  await show("add");
  await fern.tap("horizons-add-submit");
  fern.setKeyboardHeight(0);
  assert.equal((await fern.task(NEW_GOAL)).horizon, horizon);
  await fern.page.touchscreen.tap(200, 60);
  await fern.waitUntilGone("horizons-add-submit");

  await fern.openMenu(`horizons-task-${id}`);
  await fern.element("horizons-move-year");
  await show("move");
  await fern.tap("horizons-move-year");
  await fern.task(WEEK_GOAL, (task) => task.horizon === year);
  await fern.waitUntilGone(`horizons-task-${id}`);

  await fern.tap("horizons-period-next");
  await fern.element("horizons-period-current");
  await show("next-week");
  await fern.tap("horizons-period-current");
  await fern.swipe([350, 82], [60, 82]);
  await fern.page.waitForTimeout(700);
  await fern.tap("horizons-chip-year");
  await fern.tap(`horizons-task-${id}`);
  await fern.element("horizons-details");
  await show("details");
  await fern.swipe([4, 500], [220, 505]);
  await fern.element("horizons-period");

  await fern.tap("horizons-btn-filter");
  await show("filter");
  await fern.page.touchscreen.tap(200, 20);
  await fern.waitUntilGone("bottom-sheet");
  await fern.tap("horizons-btn-options");
  await show("options");
}
