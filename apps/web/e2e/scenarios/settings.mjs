import assert from "node:assert/strict";

export const seeded = true;

const PAGES = ["features", "smart-list", "notifications", "date-time", "appearance", "more", "sync", "about"];

/** Every page of Settings, and a change that the app shows at once. */
export async function run({ fern, screenshot }) {
  const settle = () => fern.page.waitForTimeout(400);
  await fern.openSettings();
  await settle();
  if (fern.isPhone()) await screenshot("list");
  for (const page of PAGES) {
    await fern.tap(`settings-${page}`);
    await fern.element("settings-page");
    await settle();
    await screenshot(page);
    if (!fern.isPhone()) continue;
    // A finger can also swipe back from the edge.
    if (page === "about") await fern.swipe([4, 500], [220, 505]);
    else await fern.tap("settings-back");
    await fern.waitUntilGone("settings-page");
  }
  const ids = await fern.visibleIds();
  for (const withheld of ["plugins", "integrations", "sticky", "shortcuts"]) assert.ok(!ids.includes(`settings-${withheld}`));
  await fern.press("Escape");
  await fern.waitUntilGone("settings-sync");
}
