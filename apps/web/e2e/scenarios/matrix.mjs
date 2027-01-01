import assert from "node:assert/strict";

export const seeded = true;

const KEYBOARD_HEIGHT = 336;
const URGENT = "Call the bank about the new card";
const ADDED = "Buy oat milk";

/** A slow machine can take longer to draw a notice than the notice lasts. */
function holdNotices(page) {
  return page.evaluate(() => {
    window.briefTimeout = window.setTimeout;
    window.setTimeout = (callback, delay, ...rest) => window.briefTimeout(callback, delay === 5000 ? 60_000 : delay, ...rest);
  });
}

function releaseNotices(page) {
  return page.evaluate(() => {
    window.setTimeout = window.briefTimeout;
  });
}

/** Reading, moving, adding, undoing and editing in the matrix, without dragging anything. */
export async function run({ fern, screenshot, size }) {
  const { height } = fern.page.viewportSize();
  const phone = fern.isPhone();
  const settle = () => fern.page.waitForTimeout(600);
  const shot = async (label) => {
    await settle();
    await screenshot(label);
  };
  const shows = async (id) => (await fern.visibleIds()).includes(id);

  await fern.openSection("matrix");
  const urgent = await fern.task(URGENT);
  const row = `matrix-task-${urgent.id}`;
  await fern.element(row);
  await shot();

  await fern.openMenu(row);
  if (fern.touch) {
    await holdNotices(fern.page);
    await fern.element("matrix-move-to-1");
    await shot("menu");
    await fern.tap("matrix-move-to-1");
    await fern.task(URGENT, (task) => task.priority === "medium");
    await fern.element("matrix-notice");
    await shot("moved");
  } else {
    await shot("menu");
    assert.ok(!(await shows("matrix-move-to-1")), "a mouse drags");
    await fern.press("Escape");
  }

  if (fern.touch) {
    await fern.tap(`matrix-check-${urgent.id}`);
    await fern.task(URGENT, (task) => task.completed);
    await fern.tap("matrix-undo");
    await fern.task(URGENT, (task) => !task.completed);
    await releaseNotices(fern.page);
  }

  if (phone) await phoneOnly();
  else {
    await fern.tap(row);
    await shot("task");
    await fern.press("Escape");
    await fern.tap("matrix-quadrant-menu-1");
    await fern.tap("quadrant-edit");
    const dialog = await fern.element("matrix-edit-dialog");
    assert.ok(dialog.bounds.height >= height, "the dialog covers the window");
    await shot("edit");
    await fern.press("Escape");
    await fern.waitUntilGone("matrix-edit-dialog");
  }

  async function phoneOnly() {
    await fern.tap("matrix-open-3");
    await fern.element("matrix-pane-3");
    await shot("quadrant");
    const [first] = (await fern.visibleIds()).filter((id) => id.startsWith("matrix-task-"));
    await fern.swipe([200, 600], [200, 250]);
    await fern.waitUntil("the quadrant to scroll", async () => !(await shows(first)));
    assert.ok(await shows("matrix-pane-3"), "scrolling opens no task");

    await fern.tap("matrix-quadrant-menu-3");
    await fern.element("matrix-swap-with-0");
    await shot("quadrant-menu");
    await fern.tap("quadrant-edit");
    await fern.element("matrix-edit-sheet");
    await shot("edit");
    await fern.tapBesideSheet();
    await fern.waitUntilGone("matrix-edit-sheet");

    await fern.tap("matrix-floating-add");
    await fern.element("matrix-add-sheet");
    await fern.setKeyboardHeight(KEYBOARD_HEIGHT);
    await fern.type(ADDED);
    await fern.tap("matrix-add-to-2");
    await settle();
    const sheet = await fern.element("matrix-add-sheet");
    assert.ok(sheet.bounds.y + sheet.bounds.height <= height - KEYBOARD_HEIGHT, "the keyboard covers no part of the sheet");
    await shot("add");
    await fern.tap("matrix-add-submit");
    const added = await fern.task(ADDED, (task) => task.priority === "low");
    await fern.tapBesideSheet();
    await fern.waitUntilGone("matrix-add-sheet");
    await fern.setKeyboardHeight(0);

    await fern.swipe([6, 400], [220, 405]);
    await fern.tap(`matrix-task-${added.id}`);
    await fern.element("matrix-back");
    await shot("task");
    await fern.tap("matrix-back");
    await fern.element("matrix-overview-0");
  }
}
