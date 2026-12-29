// Browsers without WebGPU draw with WebGL, which can't wait for the graphics card. GPUI's renderer
// waits before it resizes the canvas, and panics when that fails.
const context = globalThis.WebGL2RenderingContext?.prototype;
if (context) {
  const { clientWaitSync } = context;
  context.clientWaitSync = function wait(sync, flags) {
    const result = clientWaitSync.call(this, sync, flags, 0);
    if (result !== this.TIMEOUT_EXPIRED) return result;
    this.finish();
    return this.CONDITION_SATISFIED;
  };
}
