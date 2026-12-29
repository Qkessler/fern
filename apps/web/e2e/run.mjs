import { mkdir, readFile, readdir } from "node:fs/promises";
import { createRequire } from "node:module";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";

import { FernPage } from "./fern_page.mjs";
import { startLocalServer } from "./local_server.mjs";
import { connectRemoteServer } from "./remote_server.mjs";
import { serveDirectory } from "./static_server.mjs";

const { chromium } = createRequire(import.meta.url)("playwright");

const SIZES = {
  phone: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true },
  tablet: { viewport: { width: 820, height: 1180 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true },
  desktop: { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 },
};
const THEMES = ["light", "dark"];
// Each case draws in software, so more of them than the processors can feed only time out.
const PARALLEL_CASES = Math.min(4, Math.max(1, Math.floor(availableParallelism() / 2)));

// Headless Chromium draws WebGPU in software only with this exact set. Without the Vulkan flags
// screenshots come out blank.
const CHROMIUM_FLAGS = [
  "--enable-unsafe-webgpu",
  "--use-webgpu-adapter=swiftshader",
  "--enable-unsafe-swiftshader",
  "--enable-features=Vulkan",
  "--use-vulkan=swiftshader",
  "--use-angle=swiftshader",
];

const { values: options, positionals: filters } = parseArgs({
  allowPositionals: true,
  options: {
    dist: { type: "string" },
    seed: { type: "string" },
    screenshots: { type: "string" },
    server: { type: "string" },
    peer: { type: "string" },
    url: { type: "string" },
    shard: { type: "string", default: "1/1" },
  },
});

const [shard, shards] = options.shard.split("/").map(Number);
if (!(shard >= 1 && shard <= shards)) {
  console.error("--shard takes <number>/<count>, such as 2/5");
  process.exit(2);
}

/** SQLite can't open an in-memory copy of a database that is still in WAL mode. */
async function readSeed(path) {
  const database = new DatabaseSync(path);
  database.exec("PRAGMA journal_mode = DELETE");
  database.exec("INSERT OR REPLACE INTO settings (key, value) VALUES ('web_connect_later', '1')");
  database.close();
  return (await readFile(path)).toString("base64");
}

/**
 * Chromium reports this box in CSS pixels when the pixel ratio is emulated, which makes Fern draw
 * at the wrong scale. Safari doesn't have it, so without it the touch sizes take the iPhone's path.
 */
function hideDevicePixelBox() {
  delete ResizeObserverEntry.prototype.devicePixelContentBoxSize;
}

async function loadScenarios() {
  const directory = new URL("./scenarios/", import.meta.url);
  const files = (await readdir(directory)).filter((file) => file.endsWith(".mjs")).sort();
  return Promise.all(files.map(async (file) => ({
    name: file.replace(/\.mjs$/, ""),
    ...(await import(new URL(file, directory))),
  })));
}

async function runCase(browser, site, seed, { name, scenario, size, theme }) {
  const server = scenario.syncs ? await site.startCase() : undefined;
  const url = server?.url ?? site.url;
  const context = await browser.newContext({ ...SIZES[size], colorScheme: theme, locale: scenario.locale ?? "en-US" });
  const page = await context.newPage();
  const fern = new FernPage(page, { touch: Boolean(SIZES[size].hasTouch) });
  const screenshotPath = (label) => (
    join(options.screenshots, `${name.replaceAll("/", "-")}${label ? `-${label}` : ""}.png`)
  );
  const screenshot = (label) => fern.screenshot(screenshotPath(label));
  try {
    await (server ?? site).admit(context);
    if (fern.touch) await page.addInitScript(hideDevicePixelBox);
    if (scenario.seeded) {
      await page.addInitScript((encoded) => {
        window.__fernTestSeed = Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0));
      }, seed);
    }
    if (!scenario.opensPage) await fern.open(url);
    await scenario.run({ fern, screenshot, screenshotPath, size, url, server, context });
    fern.assertHealthy();
  } catch (error) {
    await screenshot("failed").catch(() => {});
    const problems = fern.problems.filter((problem) => !error.message.includes(problem));
    throw new Error([error.stack, ...problems].join("\n"));
  } finally {
    await context.close();
    await server?.close();
  }
}

const cases = (await loadScenarios())
  .flatMap((scenario) => (scenario.sizes ?? Object.keys(SIZES)).flatMap((size) => (scenario.themes ?? THEMES).map((theme) => ({
    name: `${scenario.name}/${size}/${theme}`, scenario, size, theme,
  }))))
  .filter(({ scenario }) => !(options.url && scenario.localOnly))
  .filter(({ name }) => filters.length === 0 || filters.some((filter) => name.includes(filter)))
  .filter((_, index) => index % shards === shard - 1);
if (cases.length === 0) {
  console.error(`No scenario matches ${[...filters, `shard ${options.shard}`].join(" ")}`);
  process.exit(2);
}

/** Every scenario that syncs gets a server of its own. */
async function serveLocally() {
  const { url, close } = await serveDirectory(options.dist);
  return {
    url,
    close,
    async admit() {},
    startCase: () => startLocalServer({ dist: options.dist, serverBinary: options.server, peerBinary: options.peer }),
  };
}

await mkdir(options.screenshots, { recursive: true });
const seed = await readSeed(options.seed);
const site = options.url ? connectRemoteServer(options.url, options.peer) : await serveLocally();
let failures = 0;
async function runPending(pending) {
  const testCase = pending.shift();
  if (!testCase) return;
  const started = Date.now();
  // All pages of a browser share one process that draws. Next to a page that keeps it busy, a page that
  // starts can wait for it for over a minute.
  const browser = await chromium.launch({ channel: "chromium", args: CHROMIUM_FLAGS });
  try {
    await runCase(browser, site, seed, testCase);
    console.log(`ok    ${testCase.name} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
  } catch (error) {
    failures += 1;
    console.error(`FAIL  ${testCase.name}\n${error.message}`);
  } finally {
    await browser.close();
  }
  await runPending(pending);
}
// On a shared server, scenarios that sync would see each other's edits.
const [oneByOne, together] = [true, false].map((alone) => (
  cases.filter(({ scenario }) => alone === Boolean(options.url && scenario.syncs))
));
await Promise.all(Array.from({ length: PARALLEL_CASES }, () => runPending(together)));
await runPending(oneByOne);
site.close?.();
console.log(`${cases.length - failures} of ${cases.length} passed. Screenshots: ${options.screenshots}`);
process.exitCode = failures ? 1 : 0;
