import assert from "node:assert/strict";

export const syncs = true;
export const sizes = ["phone", "desktop"];
export const themes = ["light"];

/** Countdowns travel both ways. */
export async function run({ fern, screenshot, server }) {
  const { peer } = server.peer();
  const fromPeer = server.title("Moving day");
  const fromBrowser = server.title("Concert");
  await peer("add-countdown", fromPeer, "2031-05-01");
  await peer("sync");
  await fern.connect(server);
  await fern.openSection("countdown");
  const received = await fern.waitUntil("the other device's countdown", async () => (
    (await fern.snapshot()).countdowns.find((countdown) => countdown.name === fromPeer)
  ));
  await fern.element(`countdown-card-${received.id}`);

  await fern.tap(fern.isPhone() ? "countdown-floating-add" : "countdown-add");
  await fern.tap("countdown-add-countdown");
  await fern.element("countdown-save");
  await fern.type(fromBrowser);
  await fern.tap("countdown-save");
  await fern.waitUntilSynced();
  await peer("sync");
  const countdowns = await peer("countdowns");
  assert.ok(countdowns.some((countdown) => countdown.name === fromBrowser));
  await fern.page.waitForTimeout(500);
  await screenshot("synced");
}
