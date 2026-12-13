/** Intent: Markdown previews runnable HTML in the sandboxed frame .html files use (LATT-574, item 6). */
import { describe, expect, it } from "vitest";
import { rendersHtml } from "../editor/markdown/engine/code-languages";
import { buildPreviewDocument, externalUrlFromFrameMessage, HTML_PREVIEW_OPEN_EXTERNAL } from "./html-sandbox-document";

describe("runnable HTML in Markdown", () => {
  it("runs only a plain, exactly spelled html fence", () => {
    expect(rendersHtml({ language: "html" })).toBe(true);
    expect(rendersHtml({ language: "svg" })).toBe(false);
    expect(rendersHtml({ language: "html", fence: "~~~" })).toBe(false);
    expect(rendersHtml({ language: "html", fence: "```", closeFence: "````" })).toBe(false);
  });

  it("builds an embedded document that reports its height, not scroll metrics", () => {
    const html = buildPreviewDocument("<p>hi</p><script>1</script>", "notes/a.md", new Map(), "no links", "embedded");
    expect(html).toContain("lattice:html-embed-height");
    expect(html).not.toContain("lattice:html-preview-scroll");
    expect(html).toContain("<script>1</script>");
  });

  it("inlines a project html page loaded for an iframe", () => {
    const page = `data:text/html;base64,${btoa("<b>inner</b>")}`;
    const html = buildPreviewDocument('<iframe src="../demo/x.html"></iframe>', "notes/a.md", new Map([["demo/x.html", page]]), "no links", "embedded");
    const frame = new DOMParser().parseFromString(html, "text/html").querySelector("iframe")!;
    expect(frame.getAttribute("srcdoc")).toBe("<b>inner</b>");
    expect(frame.hasAttribute("src")).toBe(false);
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
  });

  it("opens only web and mail links the frame asks for", () => {
    expect(externalUrlFromFrameMessage({ type: HTML_PREVIEW_OPEN_EXTERNAL, href: "https://example.com/a" })?.hostname).toBe("example.com");
    expect(externalUrlFromFrameMessage({ type: HTML_PREVIEW_OPEN_EXTERNAL, href: "javascript:alert(1)" })).toBeNull();
    expect(externalUrlFromFrameMessage({ type: "other", href: "https://example.com" })).toBeNull();
  });
});
