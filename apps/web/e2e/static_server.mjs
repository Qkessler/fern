import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { createServer, request as sendRequest } from "node:http";
import { extname, resolve, sep } from "node:path";

const CONTENT_TYPES = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".png": "image/png",
  ".webmanifest": "application/manifest+json",
  ".wasm": "application/wasm",
};

// The policy the app is expected to be hosted with, so scenarios catch anything it would block.
const HEADERS = {
  "cache-control": "no-store",
  "content-security-policy": [
    "default-src 'none'",
    "script-src 'self' 'wasm-unsafe-eval'",
    "style-src 'self'",
    "style-src-attr 'unsafe-inline'",
    "img-src 'self' data: blob:",
    "font-src 'self'",
    "connect-src 'self'",
    "manifest-src 'self'",
    "worker-src 'self'",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-ancestors 'none'",
  ].join("; "),
  "cross-origin-embedder-policy": "require-corp",
  "cross-origin-opener-policy": "same-origin",
  "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff",
};

function resolveInside(root, requestUrl) {
  const { pathname } = new URL(requestUrl, "http://localhost");
  const file = resolve(root, `.${decodeURIComponent(pathname === "/" ? "/index.html" : pathname)}`);
  return file.startsWith(root + sep) ? file : undefined;
}

function forward(request, response, port) {
  const upstream = sendRequest(
    { host: "127.0.0.1", port, path: request.url, method: request.method, headers: request.headers },
    (answer) => {
      response.writeHead(answer.statusCode, answer.headers);
      answer.pipe(response);
    },
  );
  upstream.on("error", () => response.writeHead(502).end());
  request.pipe(upstream);
}

/**
 * Serves `directory` to this machine only, on a free port. `/sync` goes to the fern-server on
 * `syncPort`, unless `proxy.answer` is set to something that answers in its place.
 */
export async function serveDirectory(directory, syncPort) {
  const root = resolve(directory);
  const proxy = { answer: undefined };
  const server = createServer(async (request, response) => {
    if (syncPort && request.url === "/sync") {
      if (proxy.answer) proxy.answer(request, response);
      else forward(request, response, syncPort);
      return;
    }
    try {
      const file = resolveInside(root, request.url);
      if (!file || !(await stat(file)).isFile()) throw new Error("not a file");
      response.writeHead(200, {
        ...HEADERS,
        "content-type": CONTENT_TYPES[extname(file)] ?? "application/octet-stream",
      });
      createReadStream(file).pipe(response);
    } catch {
      response.writeHead(404).end();
    }
  });
  await new Promise((listening, failed) => server.once("error", failed).listen(0, "127.0.0.1", listening));
  return {
    url: `http://127.0.0.1:${server.address().port}/`,
    proxy,
    close() {
      server.close();
      server.closeAllConnections();
    },
  };
}
