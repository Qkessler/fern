import assert from "node:assert/strict";

export const seeded = true;

export async function run({ fern, screenshot, size }) {
  const { tasks, lists } = await fern.snapshot();
  assert.ok(tasks.some((task) => task.title === "Prepare the quarterly review"));
  assert.ok(lists.some((list) => list.name === "Lisbon trip"));
  // The task list is off screen on a phone until the Tasks view has a compact layout.
  if (size !== "phone") {
    const passport = tasks.find((task) => task.title === "Renew the passport");
    await fern.element(`task-row-${passport.id}`);
  }
  await fern.page.waitForTimeout(500);
  await screenshot();
}
