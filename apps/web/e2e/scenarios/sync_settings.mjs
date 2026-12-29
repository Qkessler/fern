import assert from "node:assert/strict";

export const syncs = true;

/** A connection in use can be looked at, tried and changed in Settings. */
export async function run({ fern, screenshot, server }) {
  await fern.connect(server);
  assert.ok(!(await fern.visibleIds()).includes("sync-bar"), "a healthy connection takes no room");
  await fern.openSettings();
  await fern.tap("settings-sync");
  await fern.tap("connection-action");
  await fern.waitUntilSynced();
  await fern.page.waitForTimeout(300);
  await screenshot("connection");

  await fern.tap("connection-change");
  await fern.element("connect-token");
  await fern.page.waitForTimeout(300);
  await screenshot("form");
  await fern.tap("connect-later");
  await fern.element("connection-state");

  fern.syncMayFail = true;
  await fern.tap("connection-change");
  await fern.submitConnection({ token: "not-the-server-token", passphrase: server.passphrase });
  await fern.element("connect-problem");
  await fern.connect(server);
  await fern.element("connection-state");
}
