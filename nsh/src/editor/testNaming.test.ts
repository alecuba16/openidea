import { describe, expect, test } from "nsh/test";
import {
  isTestName,
  isTestSide,
  rankCandidates,
  resolveGotoTest,
  rustTestModuleOffset,
  subjectNamesFor,
  testNamesFor,
} from "./testNaming";

describe("test naming conventions (Go to Test)", () => {
  test("js/ts tests are .test/.spec beside the file", () => {
    expect(testNamesFor("foo.ts")).toEqual(["foo.test.ts", "foo.spec.ts"]);
    expect(testNamesFor("Button.tsx")).toEqual(["Button.test.tsx", "Button.spec.tsx"]);
  });

  test("go tests are _test, python test_/_test, ruby _spec/_test", () => {
    expect(testNamesFor("foo.go")).toEqual(["foo_test.go"]);
    expect(testNamesFor("foo.py")).toEqual(["test_foo.py", "foo_test.py"]);
    expect(testNamesFor("user.rb")).toEqual(["user_spec.rb", "user_test.rb"]);
  });

  test("jvm tests are FooTest/FooTests/TestFoo/FooIT/FooSpec", () => {
    expect(testNamesFor("Foo.java")).toEqual([
      "FooTest.java",
      "FooTests.java",
      "TestFoo.java",
      "FooIT.java",
      "FooSpec.java",
    ]);
  });

  test("c/c++ tests are _test/test_/_unittest", () => {
    expect(testNamesFor("bar.c")).toEqual(["bar_test.c", "test_bar.c", "bar_unittest.c"]);
  });

  test("rust tests are same-name or _test/_tests, plus integration tests/", () => {
    expect(testNamesFor("lexer.rs")).toEqual(["lexer.rs", "lexer_test.rs", "lexer_tests.rs"]);
    expect(isTestSide("/p/tests/lexer.rs")).toBe(true);
    expect(isTestSide("/p/src/lexer.rs")).toBe(false);
  });

  test("subjects strip the test half of each convention", () => {
    expect(subjectNamesFor("FooTest.java")).toEqual(["Foo.java"]);
    expect(subjectNamesFor("TestFoo.java")).toEqual(["Foo.java"]);
    expect(subjectNamesFor("FooTests.kt")).toEqual(["Foo.kt"]);
    expect(subjectNamesFor("foo_test.go")).toEqual(["foo.go"]);
    expect(subjectNamesFor("test_foo.py")).toEqual(["foo.py"]);
    expect(subjectNamesFor("foo_test.py")).toEqual(["foo.py"]);
    expect(subjectNamesFor("lexer.rs")).toEqual(["lexer.rs"]);
    expect(subjectNamesFor("foo.spec.ts").slice(0, 3)).toEqual(["foo.ts", "foo.tsx", "foo.js"]);
  });

  test("recognises test file names, and names that merely contain test-like words", () => {
    for (const n of [
      "FooTest.java",
      "TestFoo.java",
      "FooTests.cs",
      "foo_test.go",
      "test_foo.py",
      "conftest.py",
      "foo.test.tsx",
      "foo.spec.js",
      "foo_spec.rb",
      "bar_test.cc",
    ])
      expect(isTestName(n)).toBe(true);
    for (const n of ["Foo.java", "Test.java", "Testing.java", "foo.go", "foo.py", "foo.ts", "contest.py", "latest.ts"])
      expect(isTestName(n)).toBe(false);
  });

  test("ranks the mirrored package first, then the closest file", () => {
    const below = (p: string) => p.replace(/^\/p\/(?:a|b)\/src\/(?:main|test)\/java\//, "");
    const ranked = rankCandidates(
      "/p/a/src/main/java/com/x/Foo.java",
      [
        "/p/b/src/test/java/com/y/FooTest.java",
        "/p/a/src/test/java/com/z/FooTest.java",
        "/p/a/src/test/java/com/x/FooTest.java",
      ],
      below,
    );
    expect(ranked).toEqual([
      "/p/a/src/test/java/com/x/FooTest.java",
      "/p/a/src/test/java/com/z/FooTest.java",
      "/p/b/src/test/java/com/y/FooTest.java",
    ]);
  });

  test("finds a Rust #[cfg(test)] module", () => {
    const text = "fn a() {}\n\n#[cfg(test)]\nmod tests {\n}\n";
    expect(rustTestModuleOffset(text)).toBe(text.indexOf("#[cfg"));
    expect(rustTestModuleOffset("fn a() {}")).toBeNull();
  });

  test("resolves a source file to its ranked tests, dropping its own path", async () => {
    const found = await resolveGotoTest("/p/src/lexer.rs", (name) =>
      name === "lexer.rs"
        ? ["/p/src/lexer.rs", "/p/tests/lexer.rs"]
        : name === "lexer_test.rs"
          ? ["/p/tests/lexer_test.rs"]
          : [],
    );
    expect(found).toEqual({
      lookFor: "test",
      candidates: ["/p/tests/lexer.rs", "/p/tests/lexer_test.rs"],
    });
  });

  test("resolves a test file to its ranked subjects, keeping only the source side", async () => {
    const found = await resolveGotoTest("/p/tests/lexer.rs", (name) =>
      name === "lexer.rs" ? ["/p/src/lexer.rs", "/p/tests/lexer.rs"] : [],
    );
    expect(found).toEqual({
      lookFor: "subject",
      candidates: ["/p/src/lexer.rs"],
    });
  });
});
