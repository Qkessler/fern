// Runs what the test asks for inside the page. With a debugger attached instead, Safari crashes.
// The simulator's graphics process crashes on Fern's draw calls, so the canvas stays blank.
for (const name of ["drawArrays", "drawElements", "drawArraysInstanced", "drawElementsInstanced"]) {
  WebGL2RenderingContext.prototype[name] = () => {};
}

/** Safari now and then reuses a connection that has just been closed. */
async function ask(path, options) {
  for (;;) {
    try {
      return await fetch(path, options);
    } catch {
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  }
}

const answer = (body) => ask("/steering/answer", { method: "POST", body: JSON.stringify(body) });
addEventListener("error", ({ message }) => answer({ problem: message }));
addEventListener("unhandledrejection", ({ reason }) => answer({ problem: String(reason) }));

async function obey() {
  await answer({ problem: "the page loaded" });
  for (;;) {
    const command = await ask("/steering/next").then((response) => response.json());
    if (!command) continue;
    const { id, script } = command;
    try {
      await answer({ id, value: new Function(script)() ?? null });
    } catch (error) {
      await answer({ id, error: String(error) });
    }
  }
}
obey();
