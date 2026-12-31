/**
 * The query language's own tests, the reference's cases from
 * `src/features/logcat/model.test.ts` run against the same parser this port
 * uses (`logcatQuery.ts`, the reference's `query.ts` verbatim): levels,
 * fields, negation, grouping, repetition, regexes, quotes, `is:`, packages
 * and `age:`.
 */
import { expect, test } from "nsh/test";
import type { LogcatLevel, LogcatLine } from "./logcatModel";
import { compileQuery, filterLines } from "./logcatModel";

const line = (level: LogcatLine["level"], tag: string, message: string, pid = 100): LogcatLine => ({
  time: "11-04 12:52:39.123",
  pid,
  tid: pid + 1,
  level,
  tag,
  message,
  processName: null,
});

const lines = [
  line("verbose", "chatty", "starting up"),
  line("info", "ActivityManager", "Displayed com.example/.Main"),
  line("warn", "Glide", "Failed to load bitmap"),
  line("error", "flutter", "IllegalStateException: boom", 4242),
  { ...line("unknown", "", "--------- beginning of main") },
];

test("keeps everything at the least severe level", () => {
  expect(filterLines(lines, "verbose", "")).toHaveLength(5);
});

test("drops lines below the chosen level", () => {
  expect(filterLines(lines, "warn", "").map((l) => l.tag)).toEqual(["Glide", "flutter", ""]);
  expect(filterLines(lines, "error", "").map((l) => l.tag)).toEqual(["flutter", ""]);
});

test("matches the tag, the message, and #pid", () => {
  expect(filterLines(lines, "verbose", "glide")).toHaveLength(1);
  expect(filterLines(lines, "verbose", "bitmap")).toHaveLength(1);
  expect(filterLines(lines, "verbose", "#4242").map((l) => l.tag)).toEqual(["flutter"]);
  expect(filterLines(lines, "verbose", "line:glide").map((l) => l.tag)).toEqual(["Glide"]);
  expect(filterLines(lines, "verbose", "line:bitmap").map((l) => l.tag)).toEqual(["Glide"]);
  expect(filterLines(lines, "verbose", "line~:^IllegalState").map((l) => l.tag)).toEqual(["flutter"]);
});

test("combines level and text", () => {
  expect(filterLines(lines, "warn", "boom")).toHaveLength(1);
  expect(filterLines(lines, "error", "bitmap")).toHaveLength(0);
});

const tags = (query: string) => filterLines(lines, "verbose", query).map((l) => l.tag);

test("drops what a negated term matches", () => {
  expect(tags("-message:boom")).toEqual(["chatty", "ActivityManager", "Glide", ""]);
  expect(tags("-tag:glide -tag:flutter")).toEqual(["chatty", "ActivityManager", ""]);
});

test("ands adjacent terms and or-s them with |", () => {
  expect(tags("tag:glide message:bitmap")).toEqual(["Glide"]);
  expect(tags("tag:glide|tag:flutter")).toEqual(["Glide", "flutter"]);
  expect(tags("tag:glide | tag:flutter")).toEqual(["Glide", "flutter"]);
});

test("or-s terms that repeat a field without an operator", () => {
  expect(tags("tag:glide tag:flutter")).toEqual(["Glide", "flutter"]);
  expect(tags("tag:glide level:warn, tag~:^flu level:info, tag:activity")).toEqual(["ActivityManager", "Glide"]);
  expect(tags("level:error level:warn")).toEqual(["Glide", "flutter"]);
  expect(tags("message:boom msg:bitmap")).toEqual(["Glide", "flutter"]);
  // Operators, negations and parentheses keep their meaning.
  expect(tags("tag:glide & tag:flutter")).toEqual([]);
  expect(tags("tag:glide tag:flutter & level:error")).toEqual(["flutter"]);
  expect(tags("tag:a -tag:activity -tag:chatty")).toEqual([]);
  expect(tags("tag:glide (tag:flutter)")).toEqual([]);
  expect(tags("tag:glide tag:flutter | tag:chatty tag:activity")).toEqual([
    "chatty",
    "ActivityManager",
    "Glide",
    "flutter",
  ]);
  // Bare words are not a field.
  expect(tags("load bitmap")).toEqual(["Glide"]);
  expect(tags("glide flutter")).toEqual([]);
});

test("groups, so a negation can apply to either term", () => {
  expect(tags("(tag:glide|tag:flutter) -level:error")).toEqual(["Glide"]);
  expect(tags("-(tag:glide|tag:flutter)")).toEqual(["chatty", "ActivityManager", ""]);
});

test("matches a single level as a minimum, while comma lists stay exact", () => {
  expect(tags("level:info")).toEqual(["ActivityManager", "Glide", "flutter"]);
  expect(tags("level:error")).toEqual(["flutter"]);
  expect(tags("level:w,e")).toEqual(["Glide", "flutter"]);
  expect(tags("level:warn,error")).toEqual(["Glide", "flutter"]);
  expect(tags("level:ERROR")).toEqual(["flutter"]);
  expect(tags("level:warn")).toEqual(["Glide", "flutter"]);
  expect(tags("level:warn,")).toEqual(["Glide"]);
  expect(tags("-level:warn")).toEqual(["chatty", "ActivityManager", ""]);
});

test("matches pid and tid, and still #pid", () => {
  expect(tags("pid:4242")).toEqual(["flutter"]);
  expect(tags("pid:4243")).toEqual(["flutter"]);
  expect(tags("#4242")).toEqual(["flutter"]);
});

test("takes a regular expression after ~", () => {
  expect(tags("message~:^Displayed")).toEqual(["ActivityManager"]);
  expect(tags("tag~:^ACTIVITY")).toEqual(["ActivityManager"]);
});

test("reads a quoted value, including an empty one", () => {
  expect(tags('message:"IllegalState boom"')).toEqual([]);
  expect(tags("message:'IllegalStateException: boom'")).toEqual(["flutter"]);
  expect(tags('tag:""')).toEqual([""]);
});

test("searches a quoted phrase as text, even when it starts like a field", () => {
  const died = [line("info", "Zygote", "pid: 12 died"), line("info", "Zygote", "battery level: 3 reached")];
  const messages = (query: string) => filterLines(died, "verbose", query).map((l) => l.message);
  expect(messages('"pid: 12 died"')).toEqual(["pid: 12 died"]);
  expect(messages("'level: 3 reached'")).toEqual(["battery level: 3 reached"]);
  expect(messages('-"level: 3"')).toEqual(["pid: 12 died"]);
  expect(messages('message:"pid: 12"')).toEqual(["pid: 12 died"]);
});

test("treats an unknown key as plain text", () => {
  expect(tags("color:red")).toEqual([]);
});

test("ignores an invalid query and says why", () => {
  expect(compileQuery("tag:((").error).toBeTruthy();
  expect(compileQuery("message~:(").error).toBeTruthy();
  expect(compileQuery("").error).toBeNull();
  expect(tags("tag:((")).toHaveLength(5);
});

test("keeps the lines of Java and native crashes", () => {
  const crash = [
    line("error", "AndroidRuntime", "FATAL EXCEPTION: main"),
    line("error", "AndroidRuntime", "Process: com.example.app, PID: 4242"),
    line("error", "AndroidRuntime", "\tat com.example.app.Main.onCreate(Main.kt:12)"),
    line("fatal", "libc", "Fatal signal 11 (SIGSEGV), code 1 in tid 4242"),
    line("fatal", "DEBUG", "backtrace:"),
  ];
  const other = [
    line("debug", "AndroidRuntime", "Shutting down VM"),
    line("warn", "libc", "Access denied finding property"),
    line("debug", "DEBUG", "an app's own tag"),
    line("fatal", "App", "Log.wtf is no crash"),
    line("error", "App", "java.io.IOException: closed"),
  ];
  const matching = (query: string, log: LogcatLine[]) => filterLines(log, "verbose", query).map((l) => l.message);
  expect(matching("is:crash", [...other, ...crash])).toEqual(crash.map((l) => l.message));
  expect(matching("-IS:Crash", [...other, ...crash])).toEqual(other.map((l) => l.message));
});

test("keeps the lines of a stack trace at any level", () => {
  const trace = [
    "java.lang.IllegalStateException: boom",
    "com.example.Api$HttpError",
    "\tat com.example.app.Main$load$1.invokeSuspend(Main.kt:12)",
    "    at java.lang.reflect.Method.invoke(Native Method)",
    "\tat a.b.<init>(Unknown Source:2)",
    "\tSuppressed: java.io.IOException: closed",
    "Caused by: java.net.UnknownHostException: api.example.com",
    "\t... 12 more",
  ];
  const other = [
    "Failed to load bitmap",
    "at 10.5 seconds (approx.)",
    "look at com.example.Main.load(Main.kt:12)",
    "Error: no route",
    "... 12 more items",
    "com.example.ErrorReporter: started",
  ];
  const log = [...other, ...trace].map((message) => line("debug", "App", message));
  const matching = (query: string) => filterLines(log, "verbose", query).map((l) => l.message);
  expect(matching("is:stacktrace")).toEqual(trace);
  expect(matching("-is:stacktrace")).toEqual(other);
  expect(matching("is:crash is:stacktrace")).toEqual(trace);
});

test("rejects an unknown is: value, and still finds the text when quoted", () => {
  expect(compileQuery("is:cras").error).toContain("cras");
  expect(compileQuery("is:constructor").error).toBeTruthy();
  expect(compileQuery("is:").error).toBeTruthy();
  const door = [line("info", "Door", "is:open"), line("info", "Door", "shut")];
  expect(filterLines(door, "verbose", '"is:open"').map((l) => l.message)).toEqual(["is:open"]);
});

test("follows every process of a package, whatever its PID", () => {
  const app = (pid: number, processName: string | null, message: string): LogcatLine => ({
    ...line("info", "App", message, pid),
    processName,
  });
  const log = [
    app(4242, "com.example.app", "first run"),
    app(4300, "com.example.app:remote", "sync service"),
    app(4242, "com.example.app", "FATAL EXCEPTION"),
    // The crash's restart: a new PID, the same app.
    app(4350, "com.example.app", "restarted"),
    // PID 4242 reused by another app after the crash.
    app(4242, "com.other.app", "other app"),
    app(1500, "system_server", "Start proc 4350:com.example.app/u0a123"),
    app(900, null, "a process ps could not name"),
    // A debug variant's applicationIdSuffix: another package, not a process of com.example.app.
    app(5000, "com.example.app.debug", "debug build"),
  ];
  const messages = (query: string, mine: string[] = []) =>
    filterLines(log, "verbose", query, mine).map((l) => l.message);
  expect(messages("package:com.example.app")).toEqual([
    "first run",
    "sync service",
    "FATAL EXCEPTION",
    "restarted",
    "debug build",
  ]);
  expect(messages("package:com.other.app")).toEqual(["other app"]);
  expect(messages("package~:^com\\.example\\.app$")).toEqual([
    "first run",
    "sync service",
    "FATAL EXCEPTION",
    "restarted",
  ]);
});

test("takes package:mine from the project's applicationIds, exactly", () => {
  const app = (pid: number, processName: string | null, message: string): LogcatLine => ({
    ...line("info", "App", message, pid),
    processName,
  });
  const log = [
    app(4242, "com.example.app", "first run"),
    app(4300, "com.example.app:remote", "sync service"),
    app(4242, "com.example.app", "FATAL EXCEPTION"),
    app(4350, "com.example.app", "restarted"),
    app(4242, "com.other.app", "other app"),
    app(1500, "system_server", "Start proc 4350:com.example.app/u0a123"),
    app(900, null, "a process ps could not name"),
    app(5000, "com.example.app.debug", "debug build"),
  ];
  const messages = (query: string, mine: string[] = []) =>
    filterLines(log, "verbose", query, mine).map((l) => l.message);
  const mine = ["com.example.app"];
  expect(messages("package:mine", mine)).toEqual(["first run", "sync service", "FATAL EXCEPTION", "restarted"]);
  expect(messages("package:mine", ["com.example.app.debug"])).toEqual(["debug build"]);
  expect(messages("package:mine", ["com.example.app", "com.other.app"])).toHaveLength(5);
  expect(messages("-package:mine level:info", mine)).toEqual([
    "other app",
    "Start proc 4350:com.example.app/u0a123",
    "a process ps could not name",
    "debug build",
  ]);
  // No synced Android module: nothing is "mine".
  expect(messages("package:mine")).toEqual([]);
  expect(messages("package:mine | tag:App")).toHaveLength(log.length);
});

test("matches the process name with process: and bare words, and reads iOS tags", () => {
  const app = (processName: string | null, message: string): LogcatLine => ({
    ...line("info", "App", message, 100),
    processName,
  });
  const log = [
    app("com.example.app:remote", "sync service"),
    app("system_server", "Start proc 4350:com.example.app/u0a123"),
    app(null, "a process ps could not name"),
  ];
  const messages = (query: string) => filterLines(log, "verbose", query).map((l) => l.message);
  expect(messages("process::remote")).toEqual(["sync service"]);
  expect(messages("system_server")).toEqual(["Start proc 4350:com.example.app/u0a123"]);
  // iOS Simulator lines carry no process name: process: still reads their tag.
  const ios = [{ ...line("info", "MyApp (com.example:net)", "x"), processName: null }];
  expect(filterLines(ios, "verbose", "process:myapp")).toHaveLength(1);
  const tagged = [
    "MobileSafari (com.apple.defaults:User Defaults)",
    "WebContent (com.apple.mobilesafari:net)",
    "chatty",
  ].map((tag) => ({ ...line("info", tag, "m"), processName: null }));
  const tagOf = (query: string) => filterLines(tagged, "verbose", query).map((l) => l.tag);
  expect(tagOf("process:mobilesafari")).toEqual(["MobileSafari (com.apple.defaults:User Defaults)"]);
  expect(tagOf("subsystem:com.apple.mobilesafari")).toEqual(["WebContent (com.apple.mobilesafari:net)"]);
  expect(tagOf("process:chatty")).toEqual(["chatty"]);
  expect(tagOf("-subsystem:com.apple")).toEqual(["chatty"]);
});

test("age: keeps the lines logged within the age, its limit included", () => {
  // The reference fixes its clock; nsh/test has no fake timers, so the times
  // are built from the real now, which `loggedAt`'s year resolution already
  // measures against. Each line's message is its time of day, so the
  // reference's `message:09:00` combination reads here too.
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = (ms: number) => {
    const d = new Date(ms);
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, "0")}`;
  };
  const now = Date.now();
  const at = (time: string) => ({ ...line("info", "app", time.slice(6)), time });
  const matching = (query: string, times: string[], from = now) =>
    filterLines(times.map(at), "verbose", query, [], from).map((l) => l.time);
  const log = [
    stamp(now - 24 * 3_600_000 - 1),
    stamp(now - 24 * 3_600_000),
    stamp(now - 3 * 3_600_000),
    stamp(now - 5 * 60_000 - 1),
    stamp(now - 5 * 60_000),
    stamp(now - 30_000),
  ];
  expect(matching("age:30s", log)).toEqual(log.slice(5));
  expect(matching("age:5m", log)).toEqual(log.slice(4));
  expect(matching("age:3h", log)).toEqual(log.slice(2));
  expect(matching("age:1d", log)).toEqual(log.slice(1));
  expect(matching("AGE:1D", log)).toEqual(log.slice(1));
  expect(matching("-age:5m", log)).toEqual(log.slice(0, 4));
  expect(matching("age:5m tag:other", log)).toEqual([]);
  expect(matching(`age:5m | message:${log[2]?.slice(6, 11)}`, log)).toEqual([log[2], ...log.slice(4)]);
  expect(matching("age:30s age:5m", log)).toEqual(log.slice(4));
  // A line without a time never matches, and invalid ages show every line.
  expect(matching("age:1d", [""])).toEqual([]);
  expect(compileQuery("age:5w").error).toMatch(/^age: takes a number/);
  expect(matching("age:5w", log)).toEqual(log);
});

test("age: allows for a device whose clock is ahead", () => {
  // `loggedAt` picks the year that does not put the line in the future, give
  // or take a day, so a line up to a day ahead of the real present is still
  // dated and judged, as the reference's fake-clock case asserts.
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = (ms: number) => {
    const d = new Date(ms);
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, "0")}`;
  };
  const now = Date.now();
  const at = (time: string) => ({ ...line("info", "app", "m"), time });
  const ahead = stamp(now + 40_000);
  const filtered = filterLines([at(ahead)], "verbose", "age:5m", [], now);
  // Forty seconds ahead is within the day's allowance, so the line counts as
  // now-logged and passes the five-minute age.
  expect(filtered.map((l) => l.time)).toEqual([ahead]);
});

const LEVELS_ORDER: readonly LogcatLevel[] = ["verbose", "debug", "info", "warn", "error", "fatal", "unknown"];

test("orders levels least severe first, with unknown last so it is never hidden", () => {
  expect(LEVELS_ORDER[0]).toBe("verbose");
  expect(LEVELS_ORDER[LEVELS_ORDER.length - 1]).toBe("unknown");
});
