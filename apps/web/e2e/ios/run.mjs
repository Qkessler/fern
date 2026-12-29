import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";

import { Safari, startAppium } from "./safari.mjs";
import { steer } from "./steered_site.mjs";

const { values: options } = parseArgs({
  options: { dist: { type: "string" }, device: { type: "string" }, wda: { type: "string" }, out: { type: "string" }, baseline: { type: "boolean" } },
});
await mkdir(options.out, { recursive: true });
const site = await steer(options.dist);
const stopAppium = await startAppium(join(options.out, "appium.log"));
let failed = 0;
let step = 0;
const safari = await Safari.open({ site, ...options });
const shot = (name) => safari.screenshot(join(options.out, `${String(++step).padStart(2, "0")}-${name}.png`));
async function check(name, run) {
  const started = Date.now();
  try {
    const note = await run();
    console.log(`ok    ${name} (${Date.now() - started} ms)${note ? `: ${JSON.stringify(note)}` : ""}`);
  } catch (error) {
    failed += 1;
    console.log(`FAIL  ${name}: ${error.message}`);
  }
  await shot(name.replaceAll(/\W+/g, "-")).catch((error) => console.log(error.message));
}

await check("boot", async () => {
  await safari.waitUntil("Fern to start", () => safari.run(
    "return Boolean(window.__fernTest) && document.getElementById('boot').hidden && document.getElementById('notice').hidden",
  ), 300_000);
  return safari.run("return { agent: navigator.userAgent, size: [innerWidth, innerHeight], ids: window.__fernTest.elements().map((e) => e.id) }");
});
await check("close Safari's tip", async () => {
  const closed = await safari.closeTip();
  await delay(5000);
  return { closed };
});
await check("find the page", () => safari.findPage());
await check("tap token field", async () => {
  await safari.tap("connect-token");
  await delay(1500);
  await shot("token-tapped");
  return safari.waitForKeyboard();
});
await check("close the keyboard", () => safari.closeKeyboard());
await check("connect later", async () => {
  await safari.tap("connect-later");
  await safari.element("floating-add");
});
await check("tap add button", async () => {
  await safari.tap("floating-add");
  await safari.element("add-sheet");
  await delay(1500);
  return safari.waitForKeyboard();
});
const field = () => safari.run(`
  const field = document.activeElement;
  if (!field.classList.contains("text-field")) return null;
  const { x, y, width, height } = field.getBoundingClientRect();
  const { offsetTop, height: visible } = visualViewport;
  return {
    type: field.type, length: field.value.length, value: field.type === "password" ? null : field.value,
    selection: [field.selectionStart, field.selectionEnd], x, y, width, height, offsetTop, visible, scrollY,
  };
`);
const expect = (condition, what) => { if (!condition) throw new Error(what); };
const onScreen = (x, y) => safari.onScreen(x, y);
const inField = async (across, down = 0.5) => {
  const { x, y, width, height } = await safari.waitUntil("a focused field", field);
  return onScreen(x + width * across, y + height * down);
};
const paste = async () => {
  const item = await safari.waitUntil("iOS's Paste", () => safari.menuItem("Paste"), 5000);
  await shot("paste-offered");
  await safari.click(item);
  await delay(1000);
};

if (!options.baseline) {
  await check("paste by tapping the empty field", async () => {
    await safari.setPasteboard("Water the plants");
    await safari.tapAt(await inField(0.05));
    await paste();
    const state = await field();
    expect(state?.value === "Water the plants", `the field has ${JSON.stringify(state)}`);
    expect(state.y + state.height <= state.offsetTop + state.visible, `the keyboard covers ${JSON.stringify(state)}`);
    return state;
  });
  await check("return adds the task", async () => {
    await safari.pressKey("Return");
    await safari.waitUntil("an empty field", async () => (await field())?.value === "");
    await safari.waitForKeyboard();
  });
  await check("autocorrect", async () => {
    await safari.pressKey("t", "e", "h", "space");
    await delay(1000);
    const state = await field();
    expect(/^the $/i.test(state?.value), `the field has ${JSON.stringify(state)}`);
    await safari.pressKey("Return");
    await safari.waitUntil("an empty field", async () => (await field())?.value === "");
  });
  await check("double tap and hold", async () => {
    await safari.pressKey("p", "l", "a", "n", "space", "b");
    await safari.tapAt(await inField(0.05), 2);
    await delay(1000);
    const word = await field();
    await shot("double-tapped");
    await safari.tapAt(await inField(0.6));
    await delay(700);
    await safari.hold(await inField(0.05));
    await delay(1000);
    const held = await field();
    expect(word.selection[1] - word.selection[0] === 4, `double tap selected ${word.selection}`);
    return { word: word.selection, held: held.selection };
  });
  await check("edit a title and notes", async () => {
    await safari.tapAt({ x: 200, y: 120 });
    await safari.waitUntil("the sheet to close", async () => !(await safari.elements()).some(({ id }) => id === "add-sheet"));
    const row = (await safari.waitUntil("a task", async () => (await safari.elements()).find(({ id }) => id.startsWith("task-row-")))).id;
    await safari.tap(row);
    await safari.element("pane-back");
    await delay(1000);
    expect(!(await field()), "opening a task opens the keyboard");
    const title = await safari.run("const { x, y, width, height } = document.querySelector('.text-field').getBoundingClientRect(); return { x, y, width, height };");
    await safari.tapAt(await onScreen(title.x + 40, title.y + title.height / 2));
    await safari.waitForKeyboard();
    await delay(800);
    const edited = await field();
    await shot("title");
    await safari.tapAt(await onScreen(title.x + 60, title.y + title.height + 22));
    await delay(1200);
    await safari.pressKey("n", "o", "t", "e", "Return", "x");
    const notes = await field();
    expect(notes?.type === "textarea" && /^note\nx$/i.test(notes.value), `the notes have ${JSON.stringify(notes)}`);
    return { title: edited, notes };
  });
  await check("elements", async () => (await safari.elements()).map(({ id }) => id));
}
await writeFile(join(options.out, "source.xml"), await safari.call("GET", "/source"));
await safari.close().catch(() => {});
stopAppium();
site.close();
process.exit(failed ? 1 : 0);
