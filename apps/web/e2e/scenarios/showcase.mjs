import assert from "node:assert/strict";

export const seeded = true;

export async function run({ fern, screenshot, size }) {
  const { tasks, lists } = await fern.snapshot();
  assert.ok(tasks.some((task) => task.title === "Prepare the quarterly review"));
  assert.ok(lists.some((list) => list.name === "Lisbon trip"));
  // A phone opens on Today, wider windows on the Inbox.
  const title = size === "phone" ? "Prepare the quarterly review" : "Renew the passport";
  await fern.element(`task-row-${tasks.find((task) => task.title === title).id}`);
  await fern.page.waitForTimeout(500);
  await screenshot();
}
