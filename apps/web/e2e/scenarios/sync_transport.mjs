import assert from "node:assert/strict";

export const syncs = true;
export const localOnly = true;
export const sizes = ["desktop"];
export const themes = ["light"];

const TOO_LARGE_BYTES = 33 * 1024 * 1024;
const SHRINKING_MS = 30_000;
const REQUEST_TIMEOUT_MS = 45_000;

/** Answers `fetch` can give that no other scenario meets. */
export async function run({ fern, server }) {
  await fern.connect(server);
  fern.syncMayFail = true;
  const answerWith = async (answer) => {
    server.proxy.answer = (request, response) => {
      request.resume();
      answer(response);
    };
    await fern.syncNow();
  };
  const failure = (pattern, timeout) => fern.waitUntil(`a failure like ${pattern}`, async () => (
    pattern.test((await fern.status()).problem ?? "")
  ), timeout);

  await answerWith((response) => response.writeHead(200, { "content-type": "application/json" }).end(Buffer.alloc(TOO_LARGE_BYTES, " ")));
  // The app asks for ever fewer rows before it gives up.
  await failure(/too large/, SHRINKING_MS);
  await answerWith((response) => response.destroy());
  await failure(/Offline/);
  await answerWith((response) => response.writeHead(200).end("<!doctype html>"));
  await failure(/not valid JSON/);
  await answerWith((response) => response.writeHead(503).end('{"error":"database locked"}'));
  await failure(/database locked/);
  await answerWith((response) => response.writeHead(426).end('{"server_protocol":9,"min_protocol":8}'));
  await failure(/IncompatibleProtocol/);

  // The last problem stays until a sync succeeds, so this one has to differ from it.
  let started;
  await answerWith(() => { started ??= Date.now(); });
  await fern.waitUntil("the request to start", () => started);
  await failure(/Offline/, REQUEST_TIMEOUT_MS + 10_000);
  assert.ok(Date.now() - started > REQUEST_TIMEOUT_MS - 5_000, "it waited for the timeout");

  server.proxy.answer = undefined;
  await fern.syncNow();
  await fern.waitUntilSynced();
}
