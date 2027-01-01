import { expect, open, test } from "nsh/test";

const sizes = [
  [1360, 800],
  [1366, 768],
  [1440, 900],
  [1920, 1080],
  [2400, 1100],
  [1020, 800],
  [720, 900],
] as const;
const scenarios = ["issues", "epic", "wide", "comments", "activity", "team", "settings"] as const;
const draft = "Local fixture draft. Check wrapping and keep this text while resizing.";

for (const scenario of scenarios) {
  test(scenario, async () => {
    const app = await open(".", {
      width: 1360,
      height: 800,
      colorScheme: "light",
      network: {},
      clock: { time: 1_786_968_000_000 },
    });
    await app.waitFor("id:fixture-data-switch");
    if (scenario !== "wide") await app.press("id:fixture-data-demo");

    let ready: string;
    switch (scenario) {
      case "epic":
        await app.press("id:issue-row-DESK-171");
        ready = "text:Developer Experience  /  DESK-171";
        break;
      case "activity":
        await app.press("id:nav-updates");
        await app.press("id:update-select-issue >> nth=0");
        ready = "id:update-reading-pane >> text:Developer Experience  /  DESK-184";
        break;
      case "team":
        await app.press("id:nav-team");
        await app.press("id:team-ticket-table >> text:DESK-184");
        ready = "id:team-issue-detail >> text:DESK-184";
        break;
      case "settings":
        await app.press("id:nav-settings");
        await app.press("id:settings-category-scope");
        ready = "label:JQL scope";
        break;
      default:
        await app.press("id:issue-row-DESK-184");
        await app.waitFor("id:issue-detail-description");
        ready = "text:Developer Experience  /  DESK-184";
        if (scenario === "comments") {
          await app.press("id:issue-comment-options-toggle");
          await app.press("id:issue-comment-write");
          await app.type("label:Comment text", draft);
          await app.keyboard.press("tab");
          ready = "id:issue-comment-editor";
        }
    }

    const background = () => app.viewStyle("id:workspace-content")?.backgroundColor;
    const light = background();
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      for (const [width, height] of sizes) {
        await app.setViewport(width, height);
        await app.waitFor(ready);
        expect(background() === light).toBe(theme === "light");
        if (scenario === "team") {
          await app.waitFor("id:team-issue-detail >> text:/^Last updated 1d ago · /");
        }
        if (scenario === "comments") {
          if (width <= 1020) {
            // Stacked metadata pushes the draft below the fold.
            await app.scroll("id:issue-detail-heading", height);
            // NSH's 700 ms hold + 300 ms scrollbar fade use real display time.
            await new Promise<void>((resolve) => setTimeout(resolve, 1100));
          }
          expect(app.value("label:Comment text")).toBe(draft);
        }
        const name = `${scenario}-${theme}-${width}x${height}.png`;
        await app.screenshot(`../../target/ui-review/native/staging/${name}`);
      }
    }
    expect(app.requests()).toEqual([]);
  }, 90_000);
}
