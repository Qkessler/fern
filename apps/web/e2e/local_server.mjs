import { execFile, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

import { serveDirectory } from "./static_server.mjs";

const run = promisify(execFile);
const START_ATTEMPTS = 100;

async function freePort() {
  const probe = createServer();
  await new Promise((listening) => probe.listen(0, "127.0.0.1", listening));
  const { port } = probe.address();
  await new Promise((closed) => probe.close(closed));
  return port;
}

async function waitUntilHealthy(port) {
  for (let attempt = 0; attempt < START_ATTEMPTS; attempt += 1) {
    const answer = await fetch(`http://127.0.0.1:${port}/health`).catch(() => undefined);
    if (answer?.ok) return;
    await delay(50);
  }
  throw new Error("fern-server didn't start");
}

/** A second device: the native client from crates/desktop_sync/examples/sync_peer.rs. */
export function nativePeer(binary, data, environment) {
  const peer = async (...command) => {
    const { stdout } = await run(binary, ["--data", data, ...command], { env: { ...process.env, ...environment } });
    return JSON.parse(stdout);
  };
  return {
    peer,
    async syncAndFind(title) {
      await peer("sync");
      return (await peer("list")).find((task) => task.title === title);
    },
  };
}

/** The app on this machine with its own empty fern-server, both gone after `close`. */
export async function startLocalServer({ dist, serverBinary, peerBinary }) {
  const directory = await mkdtemp(join(tmpdir(), "fern-e2e-"));
  const token = randomBytes(24).toString("hex");
  const passphrase = randomBytes(12).toString("hex");
  const port = await freePort();
  const server = spawn(serverBinary, ["--listen", `127.0.0.1:${port}`, "--data", join(directory, "server.db")], {
    env: { ...process.env, FERN_TOKEN: token },
    stdio: "ignore",
  });
  const site = await serveDirectory(dist, port);
  let peers = 0;
  try {
    await waitUntilHealthy(port);
  } catch (error) {
    server.kill();
    site.close();
    throw error;
  }
  return {
    url: site.url,
    proxy: site.proxy,
    token,
    passphrase,
    title: (text) => text,
    async admit() {},
    peer(changes = {}) {
      peers += 1;
      return nativePeer(peerBinary, join(directory, `peer-${peers}.db`), {
        FERN_PEER_URL: `http://127.0.0.1:${port}`,
        FERN_PEER_TOKEN: token,
        FERN_PEER_PASSPHRASE: passphrase,
        ...changes,
      });
    },
    /** What Cloudflare Access does with a request that has no valid login. */
    async expireLogin() {
      site.proxy.answer = (request, response) => {
        request.resume();
        response.writeHead(302, { location: "https://login.invalid/" }).end();
      };
    },
    async renewLogin() {
      site.proxy.answer = undefined;
    },
    async close() {
      site.close();
      server.kill();
      await rm(directory, { recursive: true, force: true });
    },
  };
}
