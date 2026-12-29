import { randomBytes } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { nativePeer } from "./local_server.mjs";

function required(name) {
  const value = process.env[name];
  if (!value) throw new Error(`set ${name} to test a published build`);
  return value;
}

/**
 * A published test build and its fern-server, behind Cloudflare Access. The server has to be empty
 * at the start of a run, because every run encrypts with a passphrase of its own.
 */
export function connectRemoteServer(url, peerBinary) {
  const token = required("FERN_WEB_TOKEN");
  const clientId = required("FERN_WEB_ACCESS_CLIENT_ID");
  const clientSecret = required("FERN_WEB_ACCESS_CLIENT_SECRET");
  const passphrase = randomBytes(12).toString("hex");
  const login = { "CF-Access-Client-Id": clientId, "CF-Access-Client-Secret": clientSecret };
  const admit = (context) => context.setExtraHTTPHeaders(login);

  /** One scenario's use of the server. Scenarios share its data, so each has titles of its own. */
  async function startCase() {
    const directory = await mkdtemp(join(tmpdir(), "fern-e2e-"));
    const label = randomBytes(3).toString("hex");
    let peers = 0;
    let context;
    const peer = (changes = {}) => {
      peers += 1;
      return nativePeer(peerBinary, join(directory, `peer-${peers}.db`), {
        FERN_PEER_URL: url,
        FERN_PEER_TOKEN: token,
        FERN_PEER_PASSPHRASE: passphrase,
        FERN_PEER_ACCESS_CLIENT_ID: clientId,
        FERN_PEER_ACCESS_CLIENT_SECRET: clientSecret,
        ...changes,
      });
    };
    return {
      url,
      token,
      passphrase,
      peer,
      title: (text) => `${text} ${label}`,
      async admit(browserContext) {
        context = browserContext;
        await admit(context);
      },
      async expireLogin() {
        await context.setExtraHTTPHeaders({});
        await context.clearCookies();
      },
      renewLogin: () => admit(context),
      /** Completes what the scenario left open, which would push the next one's tasks off the screen. */
      async close() {
        try {
          const { peer: run } = peer();
          await run("sync");
          const open = (await run("list")).filter((task) => !task.completed && !task.deleted);
          await open.reduce((previous, task) => previous.then(() => run("complete", task.id)), Promise.resolve());
          await run("sync");
        } finally {
          await rm(directory, { recursive: true, force: true });
        }
      },
    };
  }

  return { url, admit, startCase };
}
