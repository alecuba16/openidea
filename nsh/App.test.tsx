import { expect, open, test } from "nsh/test";

// The shell boots without a backend: it must still draw the welcome state and
// not throw, which is what the window shows before `openidea-server` answers.
test("draws the welcome state when no project is open", async () => {
  const app = await open("./App.tsx");
  await app.wait(300);
  expect(app.texts()).toContain("OpenIDEA");
  expect(app.texts()).toContain("No project open");
});
