import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Markdown } from "./Markdown";

// Security audit row 5 (M10 WP2): PR text is untrusted. `skipHtml` stays, no rehype-raw, so raw HTML is never
// rendered; links get the library's protocol allow-list; images never load.
afterEach(cleanup);

const html = (text: string) => render(<Markdown text={text} prr="t.md" />).container;
const hrefs = (c: HTMLElement) => Array.from(c.querySelectorAll("a")).map((a) => a.getAttribute("href"));

describe("raw HTML in markdown", () => {
  it("drops <script> and its text content stays out of the DOM as elements", () => {
    const c = html("before\n\n<script>alert(1)</script>\n\nafter");
    expect(c.querySelector("script")).toBeNull();
    expect(c.textContent).toContain("before");
    expect(c.textContent).toContain("after");
  });

  it("drops <img onerror>, inline and block", () => {
    for (const src of ['<img src=x onerror="alert(1)">', 'text <img src=x onerror=alert(1)> text', '<div onclick="x()">hi</div>']) {
      const c = html(src);
      expect(c.querySelector("img, div[onclick]")).toBeNull();
      expect(c.querySelector("[onerror], [onclick]")).toBeNull();
    }
  });

  it("drops iframe, object, embed, style, svg and form tags", () => {
    const c = html(
      '<iframe src="https://evil.example"></iframe><object data="x"></object><embed src="x"><style>a{}</style><svg onload="x()"></svg><form action="https://evil.example"><input></form>',
    );
    expect(c.querySelector("iframe, object, embed, style, svg, form")).toBeNull();
    expect(c.querySelector("[onload]")).toBeNull();
  });

  it("a markdown image never becomes an <img>: it is a link with the alt text", () => {
    const c = html("![tracking pixel](https://evil.example/p.png)");
    expect(c.querySelector("img")).toBeNull();
    const a = c.querySelector('[data-prr="t.md.image"]');
    expect(a).toHaveTextContent("tracking pixel");
    expect(a).toHaveAttribute("rel", "noopener noreferrer");
    expect(a).toHaveAttribute("target", "_blank");
  });
});

describe("link protocols", () => {
  it("keeps http, https and mailto links and opens them without opener", () => {
    const c = html("[a](https://example.com) [b](http://example.com) [c](mailto:a@example.com)");
    expect(hrefs(c)).toEqual(["https://example.com", "http://example.com", "mailto:a@example.com"]);
    c.querySelectorAll("a").forEach((a) => {
      expect(a).toHaveAttribute("rel", "noopener noreferrer");
      expect(a).toHaveAttribute("target", "_blank");
    });
  });

  it.each(["javascript:alert(1)", "JaVaScRiPt:alert(1)", "data:text/html;base64,PHNjcmlwdD4=", "vbscript:msgbox(1)", "file:///etc/passwd"])(
    "strips the href of [x](%s)",
    (url) => {
      const c = html(`[x](${url})`);
      const a = c.querySelector("a");
      const href = a?.getAttribute("href") ?? "";
      expect(href).not.toMatch(/^(javascript|data|vbscript|file):/i);
    },
  );

  it("strips a javascript: link with an entity or whitespace trick", () => {
    for (const url of ["java&#x73;cript:alert(1)", "&#106;avascript:alert(1)", "java%0ascript:alert(1)"]) {
      const c = html(`[x](${url})`);
      const href = c.querySelector("a")?.getAttribute("href") ?? "";
      expect(href.replace(/[\s\u0000-\u001f]/g, "")).not.toMatch(/^javascript:/i);
    }
  });

  it("strips a javascript: reference-style link", () => {
    const c = html("[x][1]\n\n[1]: javascript:alert(1)");
    expect(c.querySelector("a")?.getAttribute("href") ?? "").not.toMatch(/^javascript:/i);
  });

  it("autolinks: bare URLs and <url> become safe links, javascript: does not link", () => {
    const c = html("see https://example.com/x and <https://example.org> and www.example.net and javascript:alert(1) and <javascript:alert(1)>");
    const list = hrefs(c);
    expect(list).toContain("https://example.com/x");
    expect(list).toContain("https://example.org");
    expect(list.every((h) => !/^javascript:/i.test(h ?? ""))).toBe(true);
  });
});

describe("hostile text stays text", () => {
  it("HTML in headings, emphasis and tables is shown as text, not parsed", () => {
    const c = html("# <b onmouseover=x>title</b>\n\n| a |\n| - |\n| <img src=x onerror=y> |");
    expect(c.querySelector("b, img")).toBeNull();
    expect(c.querySelector("[onmouseover], [onerror]")).toBeNull();
  });

  it("entities do not turn back into tags", () => {
    const c = html("&lt;script&gt;alert(1)&lt;/script&gt;");
    expect(c.querySelector("script")).toBeNull();
    expect(c.textContent).toBe("<script>alert(1)</script>");
  });

  it("code spans and fences keep markup as text", () => {
    const c = html("`<script>x</script>`\n\n```html\n<img src=x onerror=alert(1)>\n```");
    expect(c.querySelector("script, img")).toBeNull();
    expect(c.textContent).toContain("<img src=x onerror=alert(1)>");
  });
});
