import assert from "node:assert/strict";

export const seeded = true;

const SECTIONS = ["calendar", "habits", "pomodoro", "matrix", "countdown", "horizons", "life-clock", "tasks"];

/** Every section, and what stays of the tabs when Settings hides one. */
export async function run({ fern, screenshot }) {
  const settle = () => fern.page.waitForTimeout(500);
  for (const section of SECTIONS) {
    await fern.openSection(section);
    await settle();
    await screenshot(section);
  }
  if (!fern.isPhone()) return;

  await fern.tap("bottom-tab-more");
  await fern.element("more-section-matrix");
  await settle();
  await screenshot("more");
  await fern.openSettings();
  await fern.tap("settings-features");
  await fern.tap("settings-feature-2");
  await fern.tap("settings-back");
  await fern.tap("settings-close");
  await fern.waitUntilGone("bottom-tab-section-habits");
  assert.ok((await fern.visibleIds()).filter((id) => id.startsWith("bottom-tab-")).length === 5, "another section takes the free tab");
}
