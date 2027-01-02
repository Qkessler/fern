// iOS slides the whole page up when its keyboard opens, even one that can't scroll. Fern lays itself
// out above the keyboard, so the page belongs where it was.

const viewport = window.visualViewport;

if (viewport) {
  const { get: offsetTop } = Object.getOwnPropertyDescriptor(VisualViewport.prototype, "offsetTop");

  // iOS reports a slide twice, as this offset and in the place of every element, and GPUI adds the two.
  // Nothing else scrolls this page.
  Object.defineProperty(viewport, "offsetTop", {
    get: () => Math.max(0, offsetTop.call(viewport) - window.scrollY),
    configurable: true,
  });

  const putBack = () => {
    const isZoomed = Math.abs(viewport.scale - 1) > 0.01;
    if (!isZoomed && (window.scrollY || offsetTop.call(viewport))) window.scrollTo(0, 0);
  };
  for (const target of [viewport, window]) {
    for (const name of ["resize", "scroll"]) target.addEventListener(name, putBack);
  }
}
