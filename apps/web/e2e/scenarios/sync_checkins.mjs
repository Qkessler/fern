import assert from "node:assert/strict";

export const syncs = true;
export const themes = ["light"];

/** Habits and check-ins in both directions, encrypted, and a reload. */
export async function run({ fern, screenshot, server }) {
  const fromBrowser = server.title("Water the plants");
  const fromPeer = server.title("Read a chapter");
  const { peer } = server.peer();
  const habitOnPeer = async (name) => {
    await peer("sync");
    return (await peer("list-habits")).find((habit) => habit.name === name);
  };
  const habit = (name, matches = () => true) => fern.waitUntil(`the habit "${name}" in the store`, async () => (
    (await fern.snapshot()).habits.find((other) => other.name === name && matches(other))
  ));
  const isDone = ({ checkins }) => checkins.some((checkin) => checkin.done);
  await fern.connect(server);

  await fern.openSection("habits");
  await fern.tap(fern.isPhone() ? "habit-floating-add" : "habit-add");
  await fern.element("habit-edit-name");
  await fern.page.waitForTimeout(500);
  await fern.type(fromBrowser);
  await fern.tap("habit-edit-save");
  const created = await habit(fromBrowser);
  await fern.waitUntilGone("habit-edit-save");
  await fern.waitUntilSynced();
  const received = await habitOnPeer(fromBrowser);
  assert.deepEqual(received?.done, [], "the new habit reached the other device");

  await peer("check-in", received.id);
  const { id } = await peer("add-habit", fromPeer);
  await peer("sync");
  await fern.syncNow();
  await habit(fromBrowser, isDone);
  await habit(fromPeer, (other) => !isDone(other));

  await fern.openSection("habits");
  const [date] = (await habit(fromBrowser)).checkins.map((checkin) => checkin.date);
  await fern.tap(`checkin-${id}-${date}`);
  await habit(fromPeer, isDone);
  await fern.waitUntilSynced();
  assert.deepEqual((await habitOnPeer(fromPeer)).done, [date], "the check-in reached the other device");
  await fern.element(`habit-row-${created.id}`);
  await screenshot("synced");

  await fern.waitUntilSaved();
  const before = await fern.snapshot();
  await fern.reload();
  assert.deepEqual(await fern.snapshot(), before);
  await fern.waitUntilSynced();
}
