import assert from "node:assert/strict";

import { installClock, suspend } from "../clock.mjs";

export const syncs = true;
export const localOnly = true;
export const opensPage = true;
export const sizes = ["phone", "desktop"];
export const themes = ["light"];

const FROM_PEER = "Read the paper";

/** Focus sessions travel both ways. */
export async function run({ fern, screenshot, server, url }) {
  const { peer } = server.peer();
  await peer("focus", FROM_PEER, "25");
  await peer("sync");
  await installClock(fern.page);
  await fern.open(url);
  await fern.connect(server);
  await fern.openSection("pomodoro");
  await fern.waitUntil("the other device's session", async () => (
    (await fern.snapshot()).focusSessions.some((session) => session.title === FROM_PEER)
  ));

  const phone = fern.isPhone();
  await fern.tap(phone ? "focus-page-start" : "focus-play");
  await fern.element(phone ? "focus-page-end" : "focus-stop");
  await suspend(fern.page, 26);
  const [recorded] = await fern.waitUntil("the finished Pomodoro", async () => {
    const { focusSessions } = await fern.snapshot();
    return focusSessions.length === 2 && focusSessions;
  });
  await fern.waitUntilSynced();
  await peer("sync");
  const received = (await peer("sessions")).find((session) => session.id === recorded.id);
  assert.equal(received?.endedAt, recorded.endedAt);
  if (phone) await fern.tap("focus-open-records");
  await fern.page.waitForTimeout(500);
  await screenshot("synced");
}
