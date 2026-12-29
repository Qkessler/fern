import assert from "node:assert/strict";

export const syncs = true;
export const sizes = ["phone"];
export const themes = ["light"];

/** A task planned in the calendar reaches the other device, and its edits come back. */
export async function run({ fern, server }) {
  const planned = server.title("Water the plants");
  const received = server.title("Call the dentist");
  const { peer, syncAndFind } = server.peer();
  await fern.connect(server);
  await fern.openSection("calendar");

  await fern.tap("calendar-floating-add");
  await fern.element("calendar-task-editor-add");
  await fern.type(planned);
  await fern.tap("calendar-task-editor-add");
  const { id, dueDate } = await fern.task(planned, (task) => Boolean(task.dueDate));
  await fern.waitUntilSynced();
  const copy = await syncAndFind(planned);
  assert.ok(copy, "the task planned in the browser reached the other device");
  await fern.element(`calendar-row-${dueDate}-${id}`);

  await fern.openMenu(`calendar-row-${dueDate}-${id}`);
  await fern.tap("task-menu-date-1");
  const moved = await fern.task(planned, (task) => task.dueDate !== dueDate);
  await fern.element(`calendar-row-${moved.dueDate}-${id}`);
  await fern.waitUntilSynced();

  await syncAndFind(planned);
  await peer("complete", copy.id);
  await peer("add", received);
  await peer("sync");
  await fern.syncNow();
  await fern.openSection("calendar");
  const added = await fern.task(received);
  await fern.waitUntilGone(`calendar-row-${moved.dueDate}-${id}`);
  await fern.tap("calendar-more-button");
  await fern.tap("calendar-arrange");
  await fern.element(`arrange-task-${added.id}`);
}
