import assert from "node:assert/strict";

export const syncs = true;
export const locale = "de-DE";
export const sizes = ["phone"];

/** The longest texts of the connection form and the sync bar, on the narrowest screen. */
export async function run({ fern, screenshot, server }) {
  const { peer } = server.peer();
  await peer("add", server.title("Verschlüsselt"));
  await peer("sync");

  fern.syncMayFail = true;
  await fern.submitConnection({ token: server.token, passphrase: "falsch" });
  await fern.element("connect-problem");
  assert.equal(await fern.page.evaluate(() => window.__fernTest.locale()), "de");
  await screenshot("form");
  await fern.connect(server);

  await server.expireLogin();
  await fern.tap("sync-action");
  await fern.waitForProblem("LoginExpired");
  await fern.page.waitForTimeout(500);
  await screenshot("login");
}
