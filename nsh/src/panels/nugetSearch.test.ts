/**
 * The NuGet search answer, as `parseSearch` flattens it: every source's
 * packages, one entry per id with the versions each source answered, an exact
 * search reversed, a `problems` array an error. The reference's own
 * flattening is `searchPackages` (`src/features/dotnet/store.ts:338`).
 */
import { expect, test } from "nsh/test";
import { parseSearch } from "./nuget";

const answer = (sources: unknown[]) =>
  JSON.stringify({ problems: [], searchResult: sources.map((packages) => ({ packages })) });

test("parseSearch flattens the sources into one entry per id with each version once", () => {
  // `latestVersion` wins over `version` in the same entry, as the reference reads it.
  const out = answer([
    [
      { id: "Serilog", latestVersion: "4.0.0" },
      { id: "Serilog.Sinks.Console", latestVersion: "6.0.0" },
    ],
    [
      { id: "Serilog", latestVersion: "4.0.0", version: "3.1.0" },
      { id: "Newtonsoft.Json", version: "13.0.3" },
    ],
  ]);
  expect(parseSearch(out)).toEqual([
    { id: "Serilog", versions: ["4.0.0"] },
    { id: "Serilog.Sinks.Console", versions: ["6.0.0"] },
    { id: "Newtonsoft.Json", versions: ["13.0.3"] },
  ]);
});

test("parseSearch takes the json slice out of the run's chatter, as jsonOutput does", () => {
  const out = `Searching Serilog...\n${answer([[{ id: "Serilog", latestVersion: "4.0.0" }]])}\nDone.`;
  expect(parseSearch(out)).toEqual([{ id: "Serilog", versions: ["4.0.0"] }]);
});

test("parseSearch reverses an exact search, the Versions order the reference draws", () => {
  const out = answer([
    [
      { id: "Serilog", latestVersion: "4.0.0" },
      { id: "Serilog", version: "3.0.1" },
    ],
  ]);
  expect(parseSearch(out, true)).toEqual([{ id: "Serilog", versions: ["4.0.0", "3.0.1"] }]);
});

test("parseSearch throws the problems the CLI reported, as the reference throws their JSON", () => {
  const out = JSON.stringify({ problems: [{ text: "no sources" }] });
  expect(() => parseSearch(out)).toThrow("no sources");
});
