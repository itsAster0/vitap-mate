import { describe, expect, it } from "vitest";

import vectors from "../../rust/vmate-shared/vectors/proxy_trim.json";
import { isTrimmedPath, TRIMMED_PATHS, trimVtopHtml } from "./trim";

const FIXTURES = "../../rust/vtop-proto/tests/fixtures";
const pages = Object.entries(
  import.meta.glob("../../rust/vtop-proto/tests/fixtures/*.html", { query: "?raw", import: "default", eager: true }),
).map(([path, html]) => ({ name: path.slice(path.lastIndexOf("/") + 1, -".html".length), html }));

describe("trimVtopHtml", () => {
  // The app's parsers read these same files (vtop-proto `trimmed_pages_parse_like_the_originals`),
  // so a trimmer change that alters one shows up here and is then checked there.
  // After an intended change: `bunx vitest run -u`, then `cargo test -p vtop-proto --test parsers`.
  it.each(pages)("$name matches its committed trimmed page", async ({ name, html }) => {
    const trimmed = trimVtopHtml(html);
    expect(trimmed.length).toBeLessThanOrEqual(html.length);
    expect(trimVtopHtml(trimmed)).toBe(trimmed);
    await expect(trimmed).toMatchFileSnapshot(`${FIXTURES}/trimmed/${name}.html`);
  });

  it("trims only listed pages, each with a fixture", () => {
    expect([...TRIMMED_PATHS].sort()).toEqual(Object.keys(vectors.paths).sort());
    const names = new Set(pages.map((page) => page.name));
    for (const [path, fixture] of Object.entries(vectors.paths)) {
      expect(isTrimmedPath(path)).toBe(true);
      expect(names).toContain(fixture);
    }
  });

  it("drops attributes only inside tags, never text or another attribute's value", () => {
    expect(trimVtopHtml('<td style="a" id=x width=5>Set width = 5 now</td>')).toBe("<td id=x>Set width = 5 now</td>");
    expect(trimVtopHtml("<td>use border=2</td>")).toBe("<td>use border=2</td>");
    expect(trimVtopHtml('<input value="A  B style=big" data-bs-toggle="x"/>')).toBe('<input value="A  B style=big"/>');
    expect(trimVtopHtml("<br/><img src=a  /><td/>")).toBe("<br/><img src=a /><td/>");
    expect(trimVtopHtml('<a title="x > y width=5"style="b"href=/z>')).toBe('<a title="x > y width=5" href=/z>');
  });

  it("ends comments, scripts and styles where the app's parser does", () => {
    const gap = "<!---->";
    expect(trimVtopHtml("<!--><p>a</p><!-- b -->")).toBe(`${gap}<p>a</p>${gap}`);
    expect(trimVtopHtml('<script>s = "<!--";</script><p>a</p>')).toBe(`${gap}<p>a</p>`);
    expect(trimVtopHtml("<STYLE>a</style ><p>b</p>")).toBe(`${gap}<p>b</p>`);
    expect(trimVtopHtml('<script>var csrfValue = "tok";</script>')).toBe('<script>var csrfValue = "tok";</script>');
    for (const open of ["<!-- a", "<script>a", "<style>a"]) expect(trimVtopHtml(`<p>x</p>${open}`)).toBe(`<p>x</p>${gap}`);
  });

  it("keeps broken tags as they came", () => {
    for (const html of ["<td", '<td class="a', "<td style=", "a < b", "</td", "<"]) expect(trimVtopHtml(html)).toBe(html);
  });

  it("stays fast on long runs of spaces, quotes and open tags", () => {
    for (const unit of [" ", "\n", "<", '"', '<a b="', "<a "]) {
      const started = performance.now();
      trimVtopHtml(`<td>${unit.repeat(200_000)}x</td>`);
      expect(performance.now() - started).toBeLessThan(1_000);
    }
  });
});
