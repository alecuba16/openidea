/**
 * The ANSI parser ported from the reference's `src/ui/ansi.test.ts`
 * (origin/main de43714b98): colon sub-parameters, SGR state kept across
 * chunks, non-SGR escapes dropped, erase-line kept as a carriage return.
 * The theme token answers a resolved colour, so `fg` compares as a string.
 */
import { expect, test } from "nsh/test";
import { token } from "nsh";
import { AnsiStream, appendSpans, spanText, type Span } from "./ansi";

const parse = (text: string) => new AnsiStream().parse(text);

test("reads colon-separated SGR colours and underline styles", () => {
  expect(parse("a\x1b[38:2::255:0:0mred\x1b[0m b")).toEqual([
    { text: "a" },
    { text: "red", fg: "rgb(255, 0, 0)" },
    { text: " b" },
  ]);
  expect(parse("\x1b[48:2:0:128:255mx\x1b[38:5:196my")).toEqual([
    { text: "x", bg: "rgb(0, 128, 255)" },
    { text: "y", fg: "rgb(255, 0, 0)", bg: "rgb(0, 128, 255)" },
  ]);
  expect(parse("\x1b[4:3mcurly\x1b[4:0m plain")).toEqual([{ text: "curly", underline: true }, { text: " plain" }]);
});

test("keeps the semicolon parameters next to colon ones", () => {
  const [span] = parse("\x1b[1;38:5:2mx");
  expect(span).toBeDefined();
  expect(span!.bold).toBe(true);
  expect(span!.fg).toBe(token("ansi-green"));
});

test("drops colon parameters it has no style for without resetting the current one", () => {
  expect(parse("\x1b[31ma\x1b[58:2::1:2:3mb\x1b[1;58:5:9mc")).toEqual([
    { text: "ab", fg: token("ansi-red") },
    { text: "c", fg: token("ansi-red"), bold: true },
  ]);
});

test("drops colon colours with missing components", () => {
  expect(parse("\x1b[31ma\x1b[38:5mb\x1b[38:2:1:2mc\x1b[48:2::1::3md")).toEqual([
    { text: "abcd", fg: token("ansi-red") },
  ]);
});

test("keeps an empty parameter next to a dropped colon one as a reset", () => {
  expect(parse("\x1b[1ma\x1b[;58:5:9mb\x1b[4mc\x1b[4:md")).toEqual([
    { text: "a", bold: true },
    { text: "b" },
    { text: "c", underline: true },
    { text: "d" },
  ]);
});

test("drops SGR-final sequences with intermediate bytes or private markers anywhere", () => {
  expect(parse("\x1b[1ma\x1b[1 mb\x1b[38:5:1?mc\x1b[1;?md")).toEqual([{ text: "abcd", bold: true }]);
});

test("keeps a style across chunks and an escape cut off at a chunk's end", () => {
  const stream = new AnsiStream();
  const first = stream.parse("\x1b[31mred");
  const second = stream.parse(" more\x1b[0m plain");
  expect(second).toEqual([{ text: " more", fg: token("ansi-red") }, { text: " plain" }]);
  expect(first.length).toBe(1);
  const cut = new AnsiStream();
  cut.parse("\x1b[3");
  const rest = cut.parse("1mred\x1b[0m");
  expect(rest).toEqual([{ text: "red", fg: token("ansi-red") }]);
});

test("drops OSC and non-CSI escapes, and keeps erase-line as a carriage return", () => {
  expect(parse("a\x1b]0;title\x07b\x1b(Bc\x1b[2Kd")).toEqual([{ text: "abc\rd" }]);
});

test("appendSpans merges neighbours of one style and spanText joins the text", () => {
  const merged = appendSpans([], [{ text: "a" }, { text: "b" }, { text: "c", fg: "red" }] satisfies Span[]);
  expect(merged).toEqual([{ text: "ab" }, { text: "c", fg: "red" }]);
  expect(spanText(merged)).toBe("abc");
});
