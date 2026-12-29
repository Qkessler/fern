import assert from "node:assert/strict";

const DONE = "Buy oat milk";
const OPEN = "Water the plants";

// A phone adds tasks from a sheet, which needs its own steps.
export const sizes = ["tablet", "desktop"];

export async function run({ fern, screenshot }) {
  assert.deepEqual((await fern.snapshot()).tasks, []);

  await fern.tap("connect-later");
  await fern.tap("quick-add-box");
  for (const title of [DONE, OPEN]) {
    await fern.type(title);
    await fern.press("Enter");
    const { id, completed } = await fern.task(title);
    assert.equal(completed, false);
    await fern.element(`task-row-${id}`);
  }
  await screenshot("added");

  const { id } = await fern.task(DONE);
  await fern.tap(`task-marker-${id}`);
  await fern.task(DONE, (task) => task.completed);
  // With another task still open, completed ones move to their folded section.
  await fern.waitUntilGone(`task-row-${id}`);
  const open = await fern.task(OPEN, (task) => !task.completed);
  await fern.element(`task-row-${open.id}`);
  assert.equal((await fern.snapshot()).tasks.length, 2);
  await screenshot("completed");
}
