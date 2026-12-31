/**
 * The Java field declaration on a source line, as `fieldAt` names it for a
 * watchpoint id (`pkg.Class#field`): the ordinary declaration cases the gutter
 * toggle acts on, and the lines that must not count (locals, methods, fields
 * inside strings, comments, text blocks, non-Java files).
 */
import { expect, test } from "nsh/test";
import { fieldAt } from "./javaField";

const JAVA = `package com.example;

public class Order {
    private final Customer customer;
    private int status;

    public void cancel() {
        String reason = "closed";
        this.status = 2;
    }
    // private int commented;
    /* private int blocked; */
    private String note = "not a field: }";
}
`;

test("names an ordinary field declaration", () => {
  expect(fieldAt("java", JAVA, 3)).toEqual({ dataId: "com.example.Order#customer", label: "Order.customer" });
  expect(fieldAt("java", JAVA, 4)).toEqual({ dataId: "com.example.Order#status", label: "Order.status" });
});

test("a local inside a method is not a field", () => {
  expect(fieldAt("java", JAVA, 7)).toBe(null);
});

test("an assignment to a field is not a declaration", () => {
  expect(fieldAt("java", JAVA, 8)).toBe(null);
});

test("a declaration inside comments or a string does not count", () => {
  expect(fieldAt("java", JAVA, 9)).toBe(null);
  expect(fieldAt("java", JAVA, 10)).toBe(null);
  expect(fieldAt("java", JAVA, 11)).toBe(null);
});

test("inner classes name their fields with the outer class", () => {
  const INNER = `package p;
class Outer {
    int a;
    class Inner {
        int b;
    }
}
`;
  expect(fieldAt("java", INNER, 2)).toEqual({ dataId: "p.Outer#a", label: "Outer.a" });
  expect(fieldAt("java", INNER, 4)).toEqual({ dataId: "p.Outer$Inner#b", label: "Inner.b" });
});

test("an unqualified file still names the type", () => {
  const NO_PKG = `class A {
    int x;
}
`;
  expect(fieldAt("java", NO_PKG, 1)).toEqual({ dataId: "A#x", label: "A.x" });
});

test("non-Java languages answer null", () => {
  expect(fieldAt("rust", JAVA, 3)).toBe(null);
  expect(fieldAt("kotlin", JAVA, 3)).toBe(null);
});

test("a line outside any type answers null", () => {
  expect(fieldAt("java", "int x;\nclass A {}\n", 0)).toBe(null);
});
