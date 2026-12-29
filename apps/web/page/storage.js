// Keeps the database in IndexedDB as two whole copies. A save replaces the older one, so the
// newest good copy is never touched, and each has a digest that shows whether it is complete.
const DATABASE = "fern";
const COPIES = "copies";
const SLOTS = ["first", "second"];
// The generation of the last save, apart from the copies so that checking it reads little.
const NEWEST = "newest";

let connection;
let current = { slot: undefined, generation: 0 };
let loaded = [];
let olderCopy = false;

function finished(request) {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function open() {
  if (connection) return connection;
  const request = indexedDB.open(DATABASE, 1);
  request.onupgradeneeded = () => request.result.createObjectStore(COPIES);
  connection = await finished(request);
  connection.onclose = () => {
    connection = undefined;
  };
  return connection;
}

async function digest(bytes) {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

async function isComplete({ bytes, sha256 }) {
  if (!(bytes instanceof Uint8Array) || !(sha256 instanceof Uint8Array)) return false;
  const actual = await digest(bytes);
  return actual.every((byte, index) => byte === sha256[index]);
}

/** Reads the complete copies, newest first. */
export async function load() {
  const store = (await open()).transaction(COPIES).objectStore(COPIES);
  const [newest, ...records] = await Promise.all([NEWEST, ...SLOTS].map((key) => finished(store.get(key))));
  const found = records.flatMap((record, index) => (record ? [{ ...record, slot: SLOTS[index] }] : []));
  const complete = await Promise.all(found.map(isComplete));
  loaded = found.filter((_, index) => complete[index]).sort((left, right) => right.generation - left.generation);
  if (loaded.length < found.length) console.warn("A saved copy of the tasks is incomplete");
  if (found.length > 0 && loaded.length === 0) throw new Error("Every saved copy of the tasks is damaged");
  current.generation = Math.max(newest ?? 0, ...found.map((record) => record.generation || 0));
  olderCopy = loaded.length > 0 && loaded[0].generation < current.generation;
  current.slot = loaded[0]?.slot;
}

async function write(record, slot) {
  const transaction = (await open()).transaction(COPIES, "readwrite", { durability: "strict" });
  const store = transaction.objectStore(COPIES);
  let overtaken = false;
  const newest = store.get(NEWEST);
  newest.onsuccess = () => {
    overtaken = newest.result >= record.generation;
    if (overtaken) {
      transaction.abort();
    } else {
      store.put(record, slot);
      store.put(record.generation, NEWEST);
    }
  };
  await new Promise((resolve, reject) => {
    transaction.oncomplete = resolve;
    transaction.onabort = () => {
      // The browser can take the lock from a page in the background. Another tab has newer tasks now.
      if (overtaken) location.reload();
      reject(transaction.error ?? new Error("the browser stopped the save"));
    };
  });
}

window.__fernStorage = {
  copies: () => loaded.map(({ bytes }) => bytes),
  /** The copy the app could open. The next save goes over the other one. */
  opened(index) {
    current.slot = loaded[index].slot;
    loaded = [];
  },
  isOlderCopy: () => olderCopy,
  /** One save at a time: the caller waits for each before it starts the next. */
  async save(bytes) {
    const slot = SLOTS.find((candidate) => candidate !== current.slot);
    const generation = current.generation + 1;
    try {
      await write({ generation, bytes, sha256: await digest(bytes) }, slot);
    } catch (error) {
      // Safari can drop the connection of a page that was in the background.
      connection?.close();
      connection = undefined;
      throw error;
    }
    current = { slot, generation };
  },
};
