import assert from "node:assert/strict";

export const syncs = true;
export const sizes = ["phone", "tablet"];
export const themes = ["light"];

/** A task moved to another quadrant moves on the other device too, and the reverse. */
export async function run({ fern, server }) {
  const title = server.title("Water the plants");
  const { peer, syncAndFind } = server.peer();
  await fern.connect(server);
  await fern.addTasks(title);
  await fern.openSection("matrix");
  const { id } = await fern.task(title);
  const row = `matrix-task-${id}`;

  await fern.openMenu(row);
  await fern.tap("matrix-move-to-0");
  await fern.task(title, (task) => task.priority === "high");
  await fern.waitUntilGone("matrix-move-to-0");
  await fern.waitUntilSynced();
  const copy = await syncAndFind(title);
  assert.equal(copy.priority, "high");

  await peer("priority", copy.id, "low");
  await peer("sync");
  await fern.syncNow();
  await fern.task(title, (task) => task.priority === "low");
  await fern.openSection("matrix");
  if (fern.isPhone()) {
    await fern.tap("matrix-open-2");
    await fern.element("matrix-pane-2");
  }
  await fern.element(row);
}
