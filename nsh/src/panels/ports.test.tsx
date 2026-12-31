/**
 * The ports panel's pure halves: the port a user typed (`parsePort`) and the
 * `config:root` key the saved ports sit under, the reference's own
 * `savedKey` / `savedPorts` split (ports.ts:15-38) with the configuration
 * standing for the session's host.
 */
import { expect, test } from "nsh/test";
import { parsePort } from "./ports";

test("parsePort reads a port number typed by the user", () => {
  expect(parsePort("3000")).toBe(3000);
  expect(parsePort(" 8080 ")).toBe(8080);
  expect(parsePort("1")).toBe(1);
  expect(parsePort("65535")).toBe(65535);
  expect(parsePort("")).toBe(null);
  expect(parsePort("  ")).toBe(null);
  expect(parsePort("0")).toBe(null);
  expect(parsePort("65536")).toBe(null);
  expect(parsePort("70000")).toBe(null);
  expect(parsePort("3000a")).toBe(null);
  expect(parsePort("30,00")).toBe(null);
  expect(parsePort("-1")).toBe(null);
});
