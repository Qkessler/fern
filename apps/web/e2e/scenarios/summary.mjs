import assert from "node:assert/strict";

export const seeded = true;

/** The report, its options, and editing it, from the lists of any screen size. */
export async function run({ fern, screenshot }) {
  const phone = fern.isPhone();
  const show = async (label) => {
    await fern.page.waitForTimeout(500);
    await screenshot(label);
  };
  if (phone) await fern.tap("todo-header-toggle-sidebar");
  const summary = await fern.waitUntil("Summary to be in the lists", async () =>
    (await fern.visibleIds()).find((id) => /^lists-item-view-(Summary|Zusammenfassung)$/.test(id)));
  await fern.tap(summary);
  await fern.element("summary-copy");
  await show("report");

  if (fern.touch) await fern.tap("summary-options");
  await fern.tap("summary-period");
  await fern.element("summary-option-0");
  await show("period");
  await fern.tap("summary-option-3");
  await fern.waitUntilGone("summary-option-0");
  await fern.tap("summary-more");
  await show("more");
  await dismissMenu(fern, phone);
  await fern.tap("add-summary-template");
  await fern.element("template-save");
  await fern.type("Weekly review with the team");
  if (phone) {
    fern.setKeyboardHeight(336);
    await show("template-keyboard");
    fern.setKeyboardHeight(0);
  }
  await fern.tap("template-save");
  await fern.waitUntilGone("template-save");
  await show("options");
  if (fern.touch) await fern.tap("summary-options-done");

  await fern.tap("summary-copy");
  await fern.element("summary-copy-markdown");
  await show("copy");
  await fern.tap("summary-copy-markdown");
  await fern.waitUntilGone("summary-copy-markdown");

  if (!fern.touch) return;
  assert.ok(!(await fern.visibleIds()).includes("summary-reset-edits"));
  await fern.tap("summary-edit");
  await fern.type("A good week. ");
  if (phone) fern.setKeyboardHeight(336);
  await fern.element("summary-reset-edits");
  await show("editing");
  fern.setKeyboardHeight(0);
  await fern.tap("summary-edit");
  await fern.element("summary-options");
  await show("edited");
  await fern.tap("summary-edit");
  await fern.tap("summary-reset-edits");
  await fern.element("confirm-dialog-confirm");
  await show("reset");
  await fern.tap("confirm-dialog-confirm");
  await fern.waitUntilGone("summary-reset-edits");
}

async function dismissMenu(fern, phone) {
  if (phone) await fern.page.touchscreen.tap(200, 20);
  else await fern.press("Escape");
}
