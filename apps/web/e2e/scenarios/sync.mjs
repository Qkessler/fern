import assert from "node:assert/strict";

export const syncs = true;

/** The first visit, then edits in both directions, encrypted, and a reload. */
export async function run({ fern, screenshot, server }) {
  const fromBrowser = server.title("Water the plants");
  const fromPeer = server.title("Call the dentist");
  const { peer, syncAndFind } = server.peer();
  await fern.element("connect-submit");
  await fern.page.waitForTimeout(300);
  await screenshot("first-visit");
  await fern.connect(server);

  await fern.addTasks(fromBrowser);
  await fern.waitUntilSynced();
  const received = await syncAndFind(fromBrowser);
  assert.ok(received, "the edit made in the browser reached the other device");

  await peer("complete", received.id);
  await peer("add", fromPeer);
  await peer("sync");
  await fern.tap("sync-action");
  await fern.task(fromPeer);
  await fern.task(fromBrowser, (task) => task.completed);
  await fern.waitUntilSynced();
  await fern.waitUntilSaved();
  await screenshot("synced");

  const before = await fern.snapshot();
  await fern.reload();
  assert.deepEqual(await fern.snapshot(), before);
  assert.ok(!(await fern.visibleIds()).includes("connect-submit"), "the connection is remembered");
  await fern.waitUntilSynced();
}
