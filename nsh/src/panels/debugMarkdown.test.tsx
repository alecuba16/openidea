import { open, test } from "nsh/test";

test("debug markdown", async () => {
  const a = await open("../../pythonPackagesHarness.tsx", {
    width: 1200,
    height: 800,
    storage: { "python-packages-harness-mode": "markdown" },
  });
  await a.waitFor("id:python-packages-harness-ready");
  await a.waitFor("text:requests");
  // Select the row first, then type: the row selection makes DetailsPane mount.
  await a.press("text:requests");
  await new Promise((r) => setTimeout(r, 300));
  await a.type("label:Search packages", "markdown-render");
  await new Promise((r) => setTimeout(r, 800));
  console.log(
    "SELECTED+TYPED:",
    JSON.stringify(
      a
        .texts()
        .filter((t) => !t.startsWith("cmd "))
        .slice(10, 30),
    ),
  );
});
