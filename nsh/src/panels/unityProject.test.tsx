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
  await app.waitFor("text:com.unity.collections 1.5.1");
  expect(app.shows("label:Model")).toBe(true);
  expect(app.shows("label:JSON")).toBe(true);
  expect(app.shows("id:unity-project-model-json")).toBe(false);
});

test("the JSON tab shows the pretty-printed model", async () => {
  const app = await harness();
  await app.waitFor("text:com.unity.collections 1.5.1");
  await app.press("label:JSON");
  await app.waitFor("id:unity-project-model-json");
  // The whole model, indented by two spaces as the reference prints it.
  const json = app.texts("id:unity-project-model-json").join("");
  expect(json).toContain('"editorVersion": "2022.3.10f1"');
  expect(json).toContain('"packages": [');
  // The Model tab's rows are not drawn behind the JSON view.
  expect(app.shows("text:com.unity.collections 1.5.1")).toBe(false);
});

test("pressing Model shows the model rows again", async () => {
  const app = await harness();
  await app.waitFor("text:com.unity.collections 1.5.1");
  await app.press("label:JSON");
  await app.waitFor("id:unity-project-model-json");
  await app.press("label:Model");
  await app.waitFor("text:com.unity.collections 1.5.1");
  expect(app.shows("id:unity-project-model-json")).toBe(false);
});
