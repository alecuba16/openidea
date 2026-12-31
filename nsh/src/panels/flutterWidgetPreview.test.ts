/**
 * The Widget Preview URL builder and its empty states, the reference's
 * `widgetPreviewUrl` (`devTools.ts`) and `WidgetPreview` messages
 * (`FlutterDevTools.tsx`).
 */
import { describe, expect, test } from "nsh/test";

import { widgetPreviewUrl, previewText } from "./flutterWidgetPreview";

describe("widgetPreviewUrl", () => {
  test("the page's query carries only the theme, as the reference's does", () => {
    expect(widgetPreviewUrl("http://localhost:1234", "dark")).toBe("http://localhost:1234/?theme=dark");
    expect(widgetPreviewUrl("http://localhost:1234", "light")).toBe("http://localhost:1234/?theme=light");
  });

  test("a trailing slash on the server follows the reference's own concatenation", () => {
    // The reference concatenates as-is; the server's URL comes from its own log line.
    expect(widgetPreviewUrl("http://localhost:1234/", "dark")).toBe("http://localhost:1234//?theme=dark");
  });
});

describe("previewText", () => {
  test("the states read as the reference's messages do", () => {
    expect(previewText({ failure: "boom" })).toBe("Flutter Widget Preview start-up failed: boom");
    expect(previewText({ starting: true })).toBe("Starting Flutter Widget Preview…");
    expect(previewText({})).toBe("");
  });
});
