// Each tab holds the whole database in memory, so two that edit would overwrite each other's work.
const LOCK = "fern-tasks";
// A tab that is reloading gives the lock up a moment after the new page asks for it.
const RELOAD_GRACE_MS = 1_000;

/** Resolves once this is the only tab with the tasks open. The browser frees the lock with the tab. */
export async function becomeOnlyTab(openElsewhere) {
  // Without HTTPS the browser offers no locks, and no digests for the saved copies either.
  if (!isSecureContext) throw new Error("This page has to be opened over HTTPS");
  return new Promise((resolve, reject) => {
    const notice = setTimeout(openElsewhere, RELOAD_GRACE_MS);
    navigator.locks
      .request(LOCK, () => {
        clearTimeout(notice);
        resolve();
        return new Promise(() => {});
      })
      .catch((error) => {
        clearTimeout(notice);
        reject(error);
      });
  });
}
