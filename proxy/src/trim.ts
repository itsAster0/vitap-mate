// What the Worker takes out of VTOP's read pages before they are compressed. A page is only
// trimmed when it is listed here, and every listed page has a fixture that vtop-proto parses
// both raw and trimmed (trim.test.ts). Outing pages must stay out: their parser reads the form's
// limits from inline script and VTOP's message from a `style`.

/** The read pages that may be trimmed and answered 304. The phone lists the same ones
 * (vmate-core `route.rs`); rust/vmate-shared/vectors/proxy_trim.json holds both to it. */
export const TRIMMED_PATHS: ReadonlySet<string> = new Set([
  "/vtop/academics/common/StudentTimeTable",
  "/vtop/examinations/doSearchExamScheduleForStudent",
  "/vtop/examinations/doStudentMarkView",
  "/vtop/examinations/examGradeView/StudentGradeHistory",
  "/vtop/examinations/examGradeView/doStudentGradeView",
  "/vtop/examinations/examGradeView/getGradeViewDetails",
  "/vtop/getDateForSemesterPreview",
  "/vtop/getStudBioHistory",
  "/vtop/processViewAttendanceDetail",
  "/vtop/processViewCalendar",
  "/vtop/processViewStudentAttendance",
  "/vtop/processViewTimeTable",
  "/vtop/proctor/viewMessagesSendByProctor",
  "/vtop/proctor/viewProctorDetails",
  "/vtop/studentsRecord/StudentProfileAllView",
]);

export function isTrimmedPath(path: string): boolean {
  return TRIMMED_PATHS.has(path);
}

/** Left where something was removed, so the text on either side stays two text nodes. */
const GAP = "<!---->";
const DROPPED_ATTRIBUTE =
  /^(?:style|width|height|align|valign|cellpadding|cellspacing|border|bgcolor|aria-.*|data-bs-.*)$/i;
const SESSION_SCRIPT = /\b(?:csrfValue|id)\s*=/;
const TAG_NAME = /[a-z][^\s/>]*/iy;
const SPACE = /\s*/y;
const ATTRIBUTE_NAME = /[^\s=>/]*/y;
const UNQUOTED_VALUE = /[^\s>]*/y;

/** Where the sticky `pattern` stops matching from `at`. */
function skip(pattern: RegExp, html: string, at: number): number {
  pattern.lastIndex = at;
  return pattern.test(html) ? pattern.lastIndex : at;
}

/** Just past the next `needle` from `at`; the end when there is none. */
function past(html: string, needle: string, at: number): number {
  const found = html.indexOf(needle, at);
  return found < 0 ? html.length : found + needle.length;
}

/** The end of the comment whose `<!--` ends at `at` (`<!-->` and `<!--->` are whole comments). */
function commentEnd(html: string, at: number): number {
  if (html.startsWith(">", at)) return at + 1;
  if (html.startsWith("->", at)) return at + 2;
  return past(html, "-->", at);
}

/** The end of the `</name>` closing the raw text that starts at `at`. */
function rawTextEnd(html: string, name: string, at: number): number {
  const close = new RegExp(`</${name}(?=[\\s/>]|$)`, "gi");
  close.lastIndex = at;
  return close.test(html) ? past(html, ">", close.lastIndex) : html.length;
}

/** A start tag's kept attributes from `at`, and where the tag ends; null when it never does. */
function trimAttributes(html: string, at: number): { kept: string; end: number } | null {
  let kept = "";
  for (;;) {
    at = skip(SPACE, html, at);
    const next = html[at];
    if (next === undefined) return null;
    if (next === ">") return { kept, end: at + 1 };
    if (next === "/") {
      // After an unquoted value the slash would join it.
      kept += kept === "" || /["'/]$/.test(kept) ? "/" : " /";
      at += 1;
      continue;
    }
    const start = at;
    at = skip(ATTRIBUTE_NAME, html, at);
    const name = html.slice(start, at);
    const equals = skip(SPACE, html, at);
    if (html[equals] === "=") {
      at = skip(SPACE, html, equals + 1);
      const quote = html[at];
      if (quote === '"' || quote === "'") {
        const close = html.indexOf(quote, at + 1);
        if (close < 0) return null;
        at = close + 1;
      } else {
        at = skip(UNQUOTED_VALUE, html, at);
      }
    }
    if (!DROPPED_ATTRIBUTE.test(name)) kept += ` ${html.slice(start, at)}`;
  }
}

/**
 * `html` without comments, `<style>`, scripts that set no session field, presentational
 * attributes and indentation. One pass that ends tags, comments and scripts where vtop-proto's
 * own scanner does (parser/html.rs), so text and attribute values are never mistaken for markup.
 * Only tabs and newlines are collapsed: the parsers tell one space from two, and from none.
 */
export function trimVtopHtml(html: string): string {
  let out = "";
  let at = 0;
  while (at < html.length) {
    const tag = html.indexOf("<", at);
    out += html.slice(at, tag < 0 ? html.length : tag).replace(/[\t\n]+/g, "\n");
    if (tag < 0) break;
    if (html.startsWith("<!--", tag)) {
      out += GAP;
      at = commentEnd(html, tag + 4);
      continue;
    }
    const nameEnd = skip(TAG_NAME, html, tag + 1);
    if (nameEnd === tag + 1) {
      out += "<";
      at = nameEnd;
      continue;
    }
    const attributes = trimAttributes(html, nameEnd);
    if (attributes === null) return out + html.slice(tag);
    const name = html.slice(tag + 1, nameEnd);
    at = attributes.end;
    if (/^(?:script|style)$/i.test(name)) {
      at = rawTextEnd(html, name, at);
      const keep = /^script$/i.test(name) && SESSION_SCRIPT.test(html.slice(attributes.end, at));
      out += keep ? html.slice(tag, at) : GAP;
      continue;
    }
    out += `<${name}${attributes.kept}>`;
  }
  return out;
}
