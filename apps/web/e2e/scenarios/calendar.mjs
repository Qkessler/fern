export const seeded = true;

const VIEWS = ["agenda", "month", "week", "day", "year"];
const LONG = "Prepare the quarterly review with everybody who took part in it last year";

const pad = (number) => String(number).padStart(2, "0");
const isoDay = (date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

/** Every view of the calendar at every size, with a title that no cell has room for. */
export async function run({ fern, screenshot, size }) {
  const settle = () => fern.page.waitForTimeout(600);
  await fern.addTasks(LONG);
  await fern.openSection("calendar");
  for (const view of VIEWS) {
    await fern.tap("calendar-mode-button");
    await fern.tap(`calendar-mode-${view}`);
    await fern.waitUntilGone(`calendar-mode-${view}`);
    await settle();
    if (view === "month") {
      const { width } = fern.page.viewportSize();
      const today = new Date();
      const week = Array.from({ length: 7 }, (_, index) => {
        const day = new Date(today);
        day.setDate(today.getDate() - today.getDay() + index);
        return `calendar-day-${isoDay(day)}`;
      });
      await fern.waitUntil("this week to end inside the window", async () => {
        const cells = (await fern.elements()).filter((element) => week.includes(element.id));
        return cells.length > 0 && cells.every(({ bounds }) => bounds.x + bounds.width <= width + 1);
      });
    }
    await screenshot(view);
  }
  if (size === "phone") return;
  await fern.tap("calendar-more-button");
  await fern.element("calendar-arrange");
  await settle();
  await screenshot("more");
}
