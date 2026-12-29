import assert from "node:assert/strict";

import { installClock, suspend } from "../clock.mjs";

export const seeded = true;
export const opensPage = true;

const TASK = "Prepare the quarterly review";

/** A session from the list to the record, and every tab of Statistics, at every size. */
export async function run({ fern, screenshot, url }) {
  const settle = () => fern.page.waitForTimeout(500);
  await installClock(fern.page);
  await fern.open(url);
  const phone = fern.isPhone();
  const before = (await fern.snapshot()).focusSessions.length;
  const { id } = await fern.task(TASK);
  await fern.openSection("pomodoro");
  await settle();
  await screenshot("timer");

  if (phone) {
    await fern.tap("focus-open-timers");
    await fern.element("focus-timers-pane");
    await settle();
    await screenshot("timers");
  }
  await fern.tap(`focus-task-${id}`);
  const end = phone ? "focus-page-end" : "focus-stop";
  await fern.element(end);
  await suspend(fern.page, 10);
  await settle();
  await screenshot("running");
  await fern.tap(end);
  await fern.element("focus-finish-question");
  await settle();
  await screenshot("question");
  await fern.tap("focus-finish-end");
  await fern.waitUntilGone("focus-finish-question");
  const { focusSessions } = await fern.snapshot();
  assert.equal(focusSessions.length, before + 1);
  assert.equal(focusSessions.filter((session) => session.taskId === id).length, 3);

  if (phone) {
    await fern.tap("focus-open-records");
    await fern.element("focus-records-pane");
    await settle();
    await screenshot("records");
    const [latest] = focusSessions;
    await fern.tap(`focus-record-${latest.id}`);
    await fern.element("bottom-sheet");
    await settle();
    await screenshot("record");
    await fern.page.touchscreen.tap(200, 20);
    await fern.waitUntilGone("bottom-sheet");
    await fern.swipe([4, 500], [220, 505]);
    await fern.element("focus-timer-pane");
  }

  await fern.tap(phone ? "focus-page-more" : "pomo-more");
  await fern.element("focus-statistics");
  await settle();
  await screenshot("more");
  await fern.tap("focus-statistics");
  const { width, height } = fern.page.viewportSize();
  for (const tab of [2, 0, 1]) {
    await fern.tap(`statistics-tab-${tab}`);
    await settle();
    await screenshot(`statistics-${tab}`);
    if (!phone) continue;
    for (const part of [2, 3]) {
      await fern.swipe([width / 2, height * 0.8], [width / 2, height * 0.15]);
      await fern.page.waitForTimeout(900);
      await screenshot(`statistics-${tab}-${part}`);
    }
  }
}
