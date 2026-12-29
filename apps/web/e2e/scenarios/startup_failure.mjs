import assert from "node:assert/strict";

export const sizes = ["phone", "desktop"];
export const locale = "de-DE";
export const opensPage = true;

export async function run({ fern, screenshot, url }) {
  await fern.page.addInitScript(() => {
    window.__fernTestSeed = new TextEncoder().encode("not a database".repeat(400));
  });
  await fern.page.goto(url);
  const message = await fern.waitUntil("the failure message", () => fern.failure());
  assert.match(message, /Fern konnte nicht gestartet werden/);
  assert.match(message, /not a database/);
  assert.match(message, /Neu laden/);
  await screenshot();
}
