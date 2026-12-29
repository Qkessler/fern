/** Cuts the newest saved copies short, from a page of the site without the app, which would save again. */
export async function damageNewest(fern, count) {
  const stylesheet = await fern.page.evaluate(() => document.querySelector("link[rel=stylesheet]").href);
  await fern.page.goto(stylesheet);
  await fern.page.evaluate(async (damaged) => {
    const finished = (request) => new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    const database = await finished(indexedDB.open("fern"));
    const copies = database.transaction("copies", "readwrite").objectStore("copies");
    const [slots, records] = await Promise.all([finished(copies.getAllKeys()), finished(copies.getAll())]);
    const newestFirst = slots
      .map((slot, index) => ({ slot, record: records[index] }))
      .filter(({ record }) => record.bytes)
      .sort((left, right) => right.record.generation - left.record.generation);
    await Promise.all(newestFirst.slice(0, damaged).map(({ slot, record }) => (
      finished(copies.put({ ...record, bytes: record.bytes.slice(0, record.bytes.length / 2) }, slot))
    )));
    database.close();
  }, count);
}
