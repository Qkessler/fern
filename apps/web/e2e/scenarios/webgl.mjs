export const sizes = ["phone"];

/** A browser without WebGPU, such as Safari before iOS 26. */
export async function run({ fern, screenshot }) {
  await fern.page.addInitScript(() => Object.defineProperty(Navigator.prototype, "gpu", { value: undefined }));
  await fern.reload();
  await fern.tap("connect-later");
  await fern.element("floating-add");
  const { width, height } = fern.page.viewportSize();
  for (const covered of [300, 0]) {
    await fern.page.setViewportSize({ width, height: height - covered });
    await fern.waitUntil("the page to fill the window", async () => {
      const { bounds } = await fern.element("bottom-tab-more");
      return bounds.y + bounds.height <= height - covered && bounds.y > height - covered - 100;
    });
  }
  await screenshot();
}
