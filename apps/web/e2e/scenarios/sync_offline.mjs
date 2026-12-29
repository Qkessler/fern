import assert from "node:assert/strict";

export const syncs = true;
export const themes = ["light"];

/** Edits made without a connection are kept, also over a reload, and sent when it is back. */
export async function run({ fern, screenshot, server, context }) {
  const editedOffline = server.title("Buy oat milk");
  const { syncAndFind } = server.peer();
  await fern.connect(server);

  fern.syncMayFail = true;
  await context.setOffline(true);
  await fern.addTasks(editedOffline);
  await fern.waitForProblem("Offline");
  await fern.waitUntilSaved();
  assert.equal((await fern.status()).unsent, true);
  assert.equal(await syncAndFind(editedOffline), undefined);
  await screenshot();

  // The page itself has to load from somewhere, so only the sync stays out of reach.
  const refuse = (route) => route.abort();
  await fern.page.route("**/sync", refuse);
  await context.setOffline(false);
  await fern.reload();
  await fern.task(editedOffline);
  await fern.waitForProblem("Offline");
  assert.equal((await fern.status()).unsent, true);

  // Coming back is enough: nothing is tapped.
  await context.setOffline(true);
  await fern.page.unroute("**/sync", refuse);
  await context.setOffline(false);
  await fern.waitUntilSynced();
  assert.ok(await syncAndFind(editedOffline));
}
