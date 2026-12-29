import assert from "node:assert/strict";

import { damageNewest } from "../damage.mjs";

export const sizes = ["desktop"];
export const themes = ["light"];

/** A half-written newest copy falls back to the one before. With no good copy nothing is replaced. */
export async function run({ fern, url }) {
  await fern.tap("connect-later");
  await fern.addTasks("Saved before");
  await fern.waitUntilSaved();
  await fern.addTasks("Saved last");
  await fern.waitUntilSaved();
  await fern.reload();
  await fern.task("Saved last");
  await fern.waitUntilSaved();

  await damageNewest(fern, 1);
  await fern.open(url);
  await fern.task("Saved before");
  await fern.addTasks("Added after the damage");
  await fern.waitUntilSaved();
  await fern.reload();
  await fern.task("Added after the damage");
  await fern.waitUntilSaved();

  await damageNewest(fern, 2);
  await fern.page.goto(url);
  await fern.page.waitForFunction(() => !document.getElementById("notice").hidden);
  assert.match(await fern.notice(), /Every saved copy of the tasks is damaged/);
  // What stops the page also shows in the console.
  assert.ok(fern.problems.every((problem) => problem.includes("damaged")), fern.problems.join("\n"));
  fern.problems.length = 0;
}
