import assert from "node:assert/strict";

export const syncs = true;

/** An expired login says so, keeps the edits, and "Sign in again" gets them sent. */
export async function run({ fern, screenshot, server }) {
  const whileLoggedOut = server.title("Renew the library card");
  const { syncAndFind } = server.peer();
  await fern.connect(server);

  fern.syncMayFail = true;
  await server.expireLogin();
  await fern.addTasks(whileLoggedOut);
  await fern.waitForProblem("LoginExpired");
  await fern.waitUntilSaved();
  assert.equal((await fern.status()).unsent, true);
  await fern.page.waitForTimeout(500);
  await screenshot();

  await server.renewLogin();
  await Promise.all([fern.page.waitForEvent("load", { timeout: 60_000 }), fern.tap("sync-action")]);
  await fern.waitUntilStarted();
  await fern.waitUntilSynced();
  assert.ok(await syncAndFind(whileLoggedOut));
}
