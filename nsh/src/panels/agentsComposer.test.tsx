/**
 * The Agents panel's own wires, driven over `agentsComposerHarness.tsx`: a
 * scripted `openidea-server` answers one session whose transcript holds a
 * pending permission request and an asynchronous question, and every
 * `agent_*` write is echoed on screen. The tests prove the request and the
 * question are answered through `agent_respond` and `agent_answer_question`
 * with the backend's own ids and reply words, that a row's context menu
 * renames the session through `agent_rename`, and that Attach File turns a
 * picked path into an `@` reference the next message carries as its files.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../agentsComposerHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:agents-harness-ready");
  return a;
}

/** The commands the harness was sent, parsed from the rows it echoes per frame. */
function wire(a: Awaited<ReturnType<typeof app>>): Call[] {
  return a
    .texts()
    .filter((t) => t.startsWith("cmd "))
    .map((t) => {
      const rest = t.slice("cmd ".length);
      const space = rest.indexOf(" ");
      const cmd = rest.slice(0, space);
      const args = JSON.parse(rest.slice(space + 1)) as Record<string, unknown>;
      return { cmd, args };
    });
}

test("a permission request is answered through agent_respond with the request's own option id", async () => {
  const a = await app();
  // The scripted session is in the list; opening it shows the pending request.
  await a.waitFor("text: scripted session");
  await a.press("text: scripted session");
  await a.waitFor("text:Allow this?");
  // The option's label is the reference's own wording for an allow_once kind.
  await a.waitFor("text:Allow Once");
  await a.press("label:Answer Allow Once");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "agent_respond"));
  const respond = wire(a)
    .filter((c) => c.cmd === "agent_respond")
    .pop();
  expect(respond?.args.task).toBe("one");
  expect(respond?.args.permission).toBe(7);
  expect(respond?.args.option).toBe("allow-once");
});

test("a question entry is answered through agent_answer_question with the JSON of its answers", async () => {
  const a = await app();
  await a.waitFor("text: scripted session");
  await a.press("text: scripted session");
  // The question card opens above the composer, as the reference pins it.
  await a.waitFor("text:Which database?");
  await a.press("label:Postgres");
  await a.press("label:Submit answers");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "agent_answer_question"));
  const answer = wire(a)
    .filter((c) => c.cmd === "agent_answer_question")
    .pop();
  expect(answer?.args.task).toBe("one");
  expect(answer?.args.question).toBe("q1");
  expect(answer?.args.answer).toBe(JSON.stringify({ db: ["Postgres"] }));
});

test("a row's context menu renames the session through agent_rename", async () => {
  const a = await app();
  await a.waitFor("text: scripted session");
  await a.rightClick("text: scripted session");
  await a.waitFor("text:Rename…");
  await a.press("text:Rename…");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "agent_rename"));
  const rename = wire(a)
    .filter((c) => c.cmd === "agent_rename")
    .pop();
  expect(rename?.args.task).toBe("one");
  expect(rename?.args.title).toBe("renamed session");
});

test("Attach File picks paths through the in-app browser and the next message carries them as its files", async () => {
  const a = await app();
  await a.waitFor("text: scripted session");
  await a.press("text: scripted session");
  // The Add Context menu offers the reference's Attach File item, open session or not.
  await a.press("label:Add Context");
  await a.waitFor("text:Attach File…");
  await a.press("text:Attach File…");
  // The picked path lands as a chip and as the mention in the draft.
  await a.waitFor("text:src/main.rs");
  await a.type("label:Message", "look at this");
  await a.press("label:Send message");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "agent_prompt"));
  const sent = wire(a)
    .filter((c) => c.cmd === "agent_prompt")
    .pop();
  const prompt = (sent?.args.prompt as { text: string; files: string[] }) ?? { text: "", files: [] };
  expect(prompt.text).toContain("@src/main.rs");
  expect(prompt.files).toEqual(["/work/repo/src/main.rs"]);
});

test("a slash draft completes the agent's commands beyond the prefix", async () => {
  const a = await app();
  await a.waitFor("id:agents-harness-ready");
  await a.waitFor("text: scripted session");
  // `tr` is not a prefix of any command: substring and in-order matches offer.
  await a.type("label:Message", "/tr");
  await a.waitUntil(() => a.value("label:Message") === "/tr");
  await a.waitFor("text:/triage");
  // Accepting a command inserts it with the leading slash and the space.
  await a.press("text:/triage");
  await a.waitUntil(() => a.value("label:Message") === "/triage ");
  // A chosen command's fixed choices complete its argument too; the draft
  // goes out first, since typing appends at the caret's end.
  await a.press("label:Send message");
  await a.type("label:Message", "/skills ");
  await a.waitFor("text:list");
  await a.press("text:list");
  await a.waitUntil(() => a.value("label:Message") === "/skills list ");
});
