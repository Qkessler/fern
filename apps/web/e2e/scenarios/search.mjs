import assert from "node:assert/strict";

export const seeded = true;

/** Finding a task, a list and nothing at all, with the filters on the way. */
export async function run({ fern, screenshot }) {
  const phone = fern.isPhone();
  const show = async (label) => {
    await fern.page.waitForTimeout(500);
    await screenshot(label);
  };
  const open = async () => {
    if (phone) {
      await fern.tap("bottom-tab-more");
      await fern.tap("more-search");
    } else if (fern.touch) await fern.tap("section-search");
    else await fern.press("ControlOrMeta+f");
    await fern.element("search-input");
  };
  await open();
  if (phone) fern.setKeyboardHeight(336);
  await show("empty");
  await fern.type("re");
  await fern.element("search-view-more");
  await show("results");
  await fern.tap("search-filter-tasks");
  if (phone) {
    const { bounds } = await fern.element("search-dropdown-lists");
    const middle = bounds.y + bounds.height / 2;
    await fern.swipe([340, middle], [100, middle]);
  }
  await fern.tap("search-dropdown-priority");
  if (phone) fern.setKeyboardHeight(0);
  await fern.element("search-choice-1");
  await show("priority");
  await fern.tap("search-choice-1");
  await fern.tap("search-menu-ok");
  await fern.waitUntilGone("search-menu-ok");
  await fern.tap("search-dropdown-date");
  await show("date");
  await fern.tap("search-choice-0");
  await fern.waitUntilGone("search-choice-0");
  await show("filtered");
  await fern.tap("search-close");
  await fern.waitUntilGone("search-input");

  await open();
  await fern.type("Find a sitter for the two cats while we are away");
  await fern.element("search-create-task");
  await show("nothing");
  await fern.tap("search-clear");
  await fern.type("quarterly review");
  const { tasks } = await fern.snapshot();
  const { id } = tasks.find((task) => task.title === "Prepare the quarterly review");
  await fern.tap(`search-task-${id}`);
  await fern.waitUntilGone("search-input");
  if (phone) await fern.element("pane-back");
  assert.equal((await fern.snapshot()).tasks.length, tasks.length);
}
