/**
 * The Unity Project window's Model / JSON tab pair, driven through
 * `unityProjectHarness.tsx`: a scripted backend over a fake WebSocket, so the
 * panel draws from the same `project_current` and `unity_project_model` the
 * server sends. The tests read the panel's own view: the Model tab's rows, and
 * the JSON tab's pretty-printed model with the reference's two-space indent.
 */
import { expect, open, test } from "nsh/test";

async function harness() {
  const app = await open("../../unityProjectHarness.tsx", { width: 1000, height: 700 });
  await app.waitFor("id:unity-project-harness-ready");
  return app;
}

test("the Model tab is active first and the JSON tab is present", async () => {
  const app = await harness();
  // The model loads from the scripted backend, so the rows are already drawn.
  await app.waitFor("text:com.unity.collections");
  expect(app.shows("text:1.5.1")).toBe(true);
  expect(app.shows("label:Model")).toBe(true);
  expect(app.shows("label:JSON")).toBe(true);
  expect(app.shows("id:unity-project-model-json")).toBe(false);
});

test("the JSON tab shows the pretty-printed model", async () => {
  const app = await harness();
  await app.waitFor("text:com.unity.collections");
  await app.press("label:JSON");
  await app.waitFor("id:unity-project-model-json");
  // The whole model, indented by two spaces as the reference prints it.
  const json = app.texts("id:unity-project-model-json").join("");
  expect(json).toContain('"editorVersion": "2022.3.10f1"');
  expect(json).toContain('"packages": [');
  // The Model tab's rows are not drawn behind the JSON view.
  expect(app.shows("text:com.unity.collections")).toBe(false);
});

test("pressing Model shows the model rows again", async () => {
  const app = await harness();
  await app.waitFor("text:com.unity.collections");
  await app.press("label:JSON");
  await app.waitFor("id:unity-project-model-json");
  await app.press("label:Model");
  await app.waitFor("text:com.unity.collections");
  expect(app.shows("id:unity-project-model-json")).toBe(false);
});

test("an assembly draws its full card, its references and the .asmref file", async () => {
  const app = await harness();
  await app.waitFor("text:Game.Core");
  // The card's fields (UnityProjectModelView.tsx:163-174).
  expect(app.shows("text:Assets/Core/Game.Core.asmdef")).toBe(true);
  expect(app.shows("text:Root namespace")).toBe(true);
  expect(app.shows("text:1000000000000000c0ffee0000000001")).toBe(true);
  expect(app.shows("text:Include: Editor")).toBe(true);
  expect(app.shows("text:Auto referenced")).toBe(true);
  // Its references, the resolved one with its target, the unresolved one
  // named as such (UnityProjectModelView.tsx:175-189).
  expect(app.shows("text:UnityEngine.CoreModule")).toBe(true);
  expect(app.shows("text:→ UnityEngine.CoreModule")).toBe(true);
  expect(app.shows("text:→ Unresolved")).toBe(true);
  // The .asmref file's own card (UnityProjectModelView.tsx:197-219).
  expect(app.shows("text:Assets/Tests/Game.Core.Tests.asmref")).toBe(true);
  expect(app.shows("text:2000000000000000c0ffee0000000002")).toBe(true);
  expect(
    app.shows("text:Game.Core → Game.Core · Assets/Core/Game.Core.asmdef · GUID:1000000000000000c0ffee0000000001"),
  ).toBe(true);
});
