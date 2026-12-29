import assert from "node:assert/strict";

export const syncs = true;
export const themes = ["light"];

/** Both sides edit the same task's notes before either syncs. Neither text is lost. */
export async function run({ fern, screenshot, server, context }) {
  const title = server.title("Plan the trip");
  const { peer, syncAndFind } = server.peer();
  await fern.connect(server);
  await fern.addTasks(title);
  await fern.waitUntilSynced();
  const { id } = await syncAndFind(title);

  fern.syncMayFail = true;
  await context.setOffline(true);
  await fern.tap(`task-row-${id}`);
  await fern.tap("task-notes-editor");
  await fern.type("Written in the browser");
  await fern.task(title, (task) => task.notes.includes("Written in the browser"));
  await peer("note", id, "Written on the other device");
  await peer("sync");

  await context.setOffline(false);
  await fern.waitUntilSynced();
  const both = (notes) => notes.includes("Written in the browser") && notes.includes("Written on the other device");
  await fern.task(title, (task) => both(task.notes));
  await fern.waitUntilSynced();
  await screenshot();
  assert.ok(both((await syncAndFind(title)).notes));
}
