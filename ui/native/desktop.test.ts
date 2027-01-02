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
const scenarios = ["issues", "epic", "wide", "comments", "threads", "inline-reply", "reply-menu", "activity", "team", "settings"] as const;
const draft = "Local fixture draft. Check wrapping and keep this text while resizing.";
const reply = "Thanks, Marco. Which Ubuntu version did you test?";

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
      case "reply-menu":
        await app.press("id:issue-row-DESK-176");
        ready = "text:Reply · Original comment unavailable";
        break;
      case "threads":
      case "inline-reply":
        await app.press("id:issue-row-DESK-179");
        ready = "text:Can we test the AppImage on a clean Wayland session?";
        if (scenario === "inline-reply") {
          await app.waitFor(ready);
          await app.scroll("id:issue-detail-heading", 5000);
          await app.press("label:Reply to Marco Silva");
          await app.type("label:Comment text", reply);
          await app.keyboard.press("tab");
          ready = "id:issue-reply-context >> text:Replying to Marco Silva";
        }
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
        if (scenario === "threads" || scenario === "inline-reply" || scenario === "reply-menu" || (scenario === "comments" && width <= 1020)) {
          // Reveal the entire conversation, or the draft below stacked metadata.
          await app.scroll("id:issue-detail-heading", scenario === "comments" ? height : 5000);
          // NSH's 700 ms hold + 300 ms scrollbar fade use real display time.
          await new Promise<void>((resolve) => setTimeout(resolve, 1100));
        }
        if (scenario === "comments") {
          expect(app.value("label:Comment text")).toBe(draft);
        }
        if (scenario === "inline-reply") {
          expect(app.value("label:Comment text")).toBe(reply);
        }
        if (scenario === "reply-menu") {
          await app.press("id:issue-comment-options-toggle");
          await app.waitFor("id:issue-comment-options-menu");
        }
        const name = `${scenario}-${theme}-${width}x${height}.png`;
        await app.screenshot(`../../target/ui-review/native/staging/${name}`);
        if (scenario === "reply-menu") await app.keyboard.press("escape");
      }
    }
    if (scenario === "threads") {
      await app.rightClick(ready);
      expect(app.menu()?.some((item) => item.label === "Copy comment" && !item.disabled)).toBe(true);
      await app.closeMenu();
      // The last viewport is a narrow, single-pane reader. Exercise the
      // confirmation flow without ever accepting a remote write.
      await app.press("label:Reply to Devon Park");
      await app.waitFor("id:issue-reply-context");
      await app.type("label:Comment text", draft);
      await app.press("label:Review reply");
      await app.waitFor("id:issue-confirmation");
      await app.press("id:issue-confirm-cancel");
      await app.waitFor("id:issue-reply-context");
      expect(app.value("label:Comment text")).toBe(draft);
    }
    expect(app.requests()).toEqual([]);
  }, 90_000);
}
