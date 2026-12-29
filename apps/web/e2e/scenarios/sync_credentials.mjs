import assert from "node:assert/strict";

export const syncs = true;

/** Refused credentials are explained, and leave nothing on the server that others can't read. */
export async function run({ fern, screenshot, server }) {
  const local = server.title("Made before connecting");
  const onServer = server.title("Encrypted on the server");
  const { peer } = server.peer();
  await peer("add", onServer);
  await peer("sync");

  await fern.tap("connect-later");
  await fern.addTasks(local);
  await fern.openSettings();
  await fern.tap("settings-sync");
  await fern.tap("connection-action");

  fern.syncMayFail = true;
  const refused = async (connection) => {
    await fern.submitConnection(connection);
    await fern.element("connect-problem");
    assert.equal((await fern.status()).sync, "off");
  };
  await refused({ token: "not-the-server-token", passphrase: server.passphrase });
  await screenshot("token");
  await refused({ token: server.token, passphrase: "not the passphrase" });
  await screenshot("passphrase");
  await refused({ token: server.token });

  const reader = server.peer();
  await reader.peer("sync");
  const stored = (await reader.peer("list")).map((task) => task.title);
  assert.ok(stored.includes(onServer) && !stored.includes(local));

  await fern.connect(server);
  await fern.task(onServer);
  assert.ok(await reader.syncAndFind(local));
}
