import { expect, test } from "nsh/test";
import { PROJECT_COLOR_COUNT, projectColorIndex, projectInitials } from "./projectBadge";

// The reference's own cases (`projectColor.test.ts`), so the two agree letter for letter.
test("projectInitials follows IDEA's AvatarUtils.initials", () => {
  expect(projectInitials("idea")).toBe("I");
  expect(projectInitials("MyProject")).toBe("MP");
  expect(projectInitials("OpenIDEA")).toBe("OI");
  expect(projectInitials("py-demo")).toBe("PD");
  expect(projectInitials("web demo")).toBe("WD");
  expect(projectInitials("a.b.c")).toBe("AC");
  expect(projectInitials("123abc")).toBe("A");
  expect(projectInitials("")).toBe("?");
});

test("a project name keeps one colour slot, in the reference's nine", () => {
  for (const name of ["tinyproj", "rust-app", "OpenIDEA", "worktrees", ""]) {
    const slot = projectColorIndex(name);
    expect(slot).toBeGreaterThanOrEqual(1);
    expect(slot).toBeLessThanOrEqual(PROJECT_COLOR_COUNT);
    // The same name must not move between the widget's two renders.
    expect(projectColorIndex(name)).toBe(slot);
  }
});
