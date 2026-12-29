import assert from "node:assert/strict";

import { damageNewest } from "../damage.mjs";

export const syncs = true;
export const sizes = ["desktop"];
export const themes = ["light"];

const LONGER_THAN_A_SYNC_MS = 4_000;

/** What the server has is never lost here, whether a save fails or a saved copy is damaged. */
export async function run({ fern, screenshot, server }) {
  const [first, second, unsaved] = ["Pack the bags", "Book the hotel", "Print the tickets"].map(server.title);
  const { syncAndFind } = server.peer();
  await fern.connect(server);
  await fern.addTasks(first);
  await fern.waitUntilSynced();
  await fern.waitUntilSaved();
  await fern.addTasks(second);
  await fern.waitUntilSynced();
  await fern.waitUntilSaved();

  await damageNewest(fern, 1);
  await fern.open(server.url);
  await fern.task(second);
  await fern.waitUntilSynced();

  await fern.page.evaluate(() => {
    const { put } = IDBObjectStore.prototype;
    window.repairStorage = () => {
      IDBObjectStore.prototype.put = put;
    };
    // A full disk ends the save like this.
    IDBObjectStore.prototype.put = function abort() {
      try {
        this.transaction.abort();
      } catch {
        // It has ended already.
      }
    };
  });
  await fern.addTasks(unsaved);
  await fern.page.waitForTimeout(LONGER_THAN_A_SYNC_MS);
  assert.equal(await syncAndFind(unsaved), undefined, "an edit that isn't saved isn't sent");
  await screenshot();
  await fern.page.evaluate(() => window.repairStorage());
  await fern.waitUntilSaved();
  await fern.waitUntilSynced();
  assert.ok(await syncAndFind(unsaved));
}
