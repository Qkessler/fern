import assert from "node:assert/strict";

import { FernPage } from "../fern_page.mjs";

export const sizes = ["phone", "desktop"];

/** Only one tab edits. The other says so, and takes over with all the tasks once it is alone. */
export async function run({ fern, screenshotPath, context, url }) {
  await fern.tap("connect-later");
  await fern.addTasks("Only once");
  await fern.waitUntilSaved();

  const second = new FernPage(await context.newPage(), { touch: fern.touch });
  await second.page.goto(url);
  assert.match(await second.waitUntil("the notice", () => second.notice()), /open in another tab/);
  assert.equal(await second.page.evaluate(() => Boolean(window.__fernTest)), false);
  await second.screenshot(screenshotPath());

  await fern.page.close();
  await second.waitUntil("the notice to go away", async () => !(await second.notice()));
  await second.waitUntilStarted();
  await second.task("Only once");
  second.assertHealthy();
}
