import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { text } from "node:stream/consumers";

import { serveDirectory } from "../static_server.mjs";

const POLL_MS = 10_000;
const ANSWER_MS = 60_000;

/** Serves a build to this machine only, and runs scripts in the page that has it open. */
export async function steer(directory) {
  const site = await serveDirectory(directory);
  const steering = await readFile(new URL("steering.js", import.meta.url));
  const waiting = [];
  const asked = new Map();
  let takeNext;
  let lastId = 0;

  async function next(response) {
    const command = waiting.shift() ?? await new Promise((resolve) => {
      takeNext = resolve;
      setTimeout(() => {
        if (takeNext === resolve) takeNext = undefined;
        resolve();
      }, POLL_MS);
    });
    response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(command ?? null));
  }

  function settle({ id, value, error, problem }) {
    if (problem) console.log(`page: ${problem}`);
    const { resolve, reject } = asked.get(id) ?? {};
    asked.delete(id);
    if (error) reject?.(new Error(error));
    else resolve?.(value);
  }

  async function passOn(request, response) {
    const file = await fetch(new URL(request.url, site.url));
    const headers = Object.fromEntries(file.headers);
    delete headers["transfer-encoding"];
    let body = Buffer.from(await file.arrayBuffer());
    if (request.url === "/") {
      headers["content-security-policy"] = headers["content-security-policy"].replace("'wasm-unsafe-eval'", "'unsafe-eval'");
      body = body.toString().replace("<head>", '<head><script src="/steering/steering.js"></script>');
    }
    response.writeHead(file.status, headers).end(body);
  }

  const server = createServer(async (request, response) => {
    if (request.url === "/steering/next") await next(response);
    else if (request.url === "/steering/answer") {
      settle(JSON.parse(await text(request)));
      response.writeHead(204).end();
    } else if (request.url === "/steering/steering.js") {
      response.writeHead(200, { "content-type": "text/javascript", "cross-origin-resource-policy": "same-origin" }).end(steering);
    } else await passOn(request, response);
  });
  server.keepAliveTimeout = 10 * ANSWER_MS;
  await new Promise((listening, failed) => server.once("error", failed).listen(0, "127.0.0.1", listening));

  return {
    url: `http://127.0.0.1:${server.address().port}/`,
    run(script) {
      const id = (lastId += 1);
      return new Promise((resolve, reject) => {
        asked.set(id, { resolve, reject });
        setTimeout(() => settle({ id, error: "the page didn't answer" }), ANSWER_MS).unref();
        const command = { id, script };
        if (takeNext) takeNext(command);
        else waiting.push(command);
        takeNext = undefined;
      });
    },
    close() {
      server.close();
      server.closeAllConnections();
      site.close();
    },
  };
}
