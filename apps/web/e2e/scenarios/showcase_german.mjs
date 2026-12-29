import assert from "node:assert/strict";

export const seeded = true;
export const locale = "de-DE";

export async function run({ fern, screenshot }) {
  assert.equal(await fern.page.evaluate(() => window.__fernTest.locale()), "de");
  await fern.page.waitForTimeout(500);
  await screenshot();
}
