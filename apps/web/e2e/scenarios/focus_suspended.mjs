import assert from "node:assert/strict";

import { installClock, suspend } from "../clock.mjs";

export const seeded = true;
export const opensPage = true;
export const sizes = ["phone"];
export const themes = ["light"];

const MINUTE = 60_000;
const SLACK = 60_000;

/** The timer after the page was suspended, and after the browser threw it away. */
export async function run({ fern, screenshot, url }) {
  const near = (actual, expected) => assert.ok(Math.abs(actual - expected) < SLACK, `${actual} is near ${expected}`);
  const recorded = (count) => fern.waitUntil(`${count} focus sessions`, async () => {
    const { focusSessions } = await fern.snapshot();
    return focusSessions.length === count && focusSessions;
  });
  await installClock(fern.page);
  await fern.open(url);
  const count = (await fern.snapshot()).focusSessions.length;
  await fern.openSection("pomodoro");
  await fern.tap("focus-page-start");
  await fern.element("focus-page-end");
  await fern.waitUntilSaved();
  const started = await fern.page.evaluate(() => Date.now());

  await suspend(fern.page, 10);
  await fern.reload();
  await fern.openSection("pomodoro");
  await fern.element("focus-page-end");
  await fern.page.waitForTimeout(500);
  await screenshot("reopened");

  await suspend(fern.page, 80);
  const [pomodoro] = await recorded(count + 1);
  near(pomodoro.endedAt, started + 25 * MINUTE);
  await fern.page.waitForTimeout(500);
  await screenshot("break");
  await fern.waitUntilSaved();
  await fern.reload();
  await fern.openSection("pomodoro");
  await fern.page.waitForTimeout(500);
  await recorded(count + 1);

  await fern.tap("focus-page-end");
  await fern.waitUntilGone("focus-page-end");
  await fern.tap("focus-mode-1");
  await fern.tap("focus-page-start");
  await fern.element("focus-page-end");
  await suspend(fern.page, 90);
  await fern.tap("focus-page-end");
  await fern.element("focus-review");
  await fern.page.waitForTimeout(500);
  await screenshot("review");
  await fern.tap("focus-review-save");
  const [stopwatch] = await recorded(count + 2);
  assert.ok(stopwatch.stopwatch);
  near(stopwatch.endedAt - stopwatch.startedAt, 90 * MINUTE);
}
