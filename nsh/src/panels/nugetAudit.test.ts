/**
 * The audit's parse layer, the reference's own `audit.test` cases: findings
 * keyed by id and resolved version, advisories deduplicated, a package
 * transitive only when transitive everywhere, deprecation reasons and
 * alternatives kept (`audit.ts:91-122`).
 */
import { expect, test } from "nsh/test";
import { auditPackageKey, parseDeprecated, parseVulnerable, type ListJson } from "./nuget";

const report: ListJson = {
  projects: [
    {
      frameworks: [
        {
          topLevelPackages: [
            {
              id: "Serilog",
              resolvedVersion: "2.0.0",
              vulnerabilities: [{ severity: "High", advisoryurl: "https://example.com/advisory" }],
            },
            {
              id: "Old.Foo",
              resolvedVersion: "1.0.0",
              deprecationReasons: ["Legacy"],
              alternativePackage: { id: "New.Foo" },
            },
          ],
          transitivePackages: [
            {
              id: "serilog",
              requestedVersion: "3.1.0",
              vulnerabilities: [{ severity: "Moderate", advisoryurl: "https://example.com/other" }],
            },
          ],
        },
      ],
    },
  ],
};

test("parseVulnerable keys findings by id and version, merging advisories", () => {
  const vulnerable = parseVulnerable(report);
  // Old.Foo is deprecated, not vulnerable, so it has no vulnerable finding.
  expect(Object.keys(vulnerable).sort()).toEqual(["serilog:2.0.0", "serilog:3.1.0"]);
  expect(vulnerable["serilog:2.0.0"]).toEqual({
    id: "Serilog",
    version: "2.0.0",
    transitive: false,
    advisories: [{ severity: "High", url: "https://example.com/advisory" }],
  });
  expect(vulnerable["serilog:3.1.0"]!.transitive).toBe(true);
});

test("a package direct in one framework is direct for the project, and advisories dedupe", () => {
  const mixed: ListJson = {
    projects: [
      {
        frameworks: [
          {
            topLevelPackages: [
              { id: "P", resolvedVersion: "1.0", vulnerabilities: [{ severity: "Low", advisoryurl: "u" }] },
            ],
          },
          {
            transitivePackages: [
              { id: "P", resolvedVersion: "1.0", vulnerabilities: [{ severity: "Low", advisoryurl: "u" }] },
            ],
          },
        ],
      },
    ],
  };
  const entry = parseVulnerable(mixed)["p:1.0"]!;
  expect(entry.transitive).toBe(false);
  expect(entry.advisories).toEqual([{ severity: "Low", url: "u" }]);
});

test("parseDeprecated keeps reasons and the alternative, keyed like the vulnerable findings", () => {
  const deprecated = parseDeprecated(report);
  expect(deprecated["old.foo:1.0.0"]).toEqual({
    id: "Old.Foo",
    version: "1.0.0",
    reasons: ["Legacy"],
    alternative: "New.Foo",
  });
  expect(Object.keys(deprecated)).toEqual(["old.foo:1.0.0"]);
});

test("auditPackageKey lowercases the id", () => {
  expect(auditPackageKey("Serilog", "2.0.0")).toBe("serilog:2.0.0");
});
