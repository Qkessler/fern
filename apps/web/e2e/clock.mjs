const MINUTE = 60_000;
const SKIPPED = "fernTestSkippedTime";

/** Lets `suspend` move the page's clock. Call it before the page opens. */
export function installClock(page) {
  return page.addInitScript((key) => {
    const RealDate = Date;
    const now = () => RealDate.now() + Number(sessionStorage.getItem(key) ?? 0);
    window.Date = class extends RealDate {
      constructor(...parts) {
        super(...(parts.length ? parts : [now()]));
      }

      static now() {
        return now();
      }
    };
  }, SKIPPED);
}

/** What an iPhone does to a page in the background: time passes, but no timer of the page fires. */
export function suspend(page, minutes) {
  return page.evaluate(([key, milliseconds]) => {
    sessionStorage.setItem(key, String(Number(sessionStorage.getItem(key) ?? 0) + milliseconds));
    document.dispatchEvent(new Event("visibilitychange"));
  }, [SKIPPED, minutes * MINUTE]);
}
