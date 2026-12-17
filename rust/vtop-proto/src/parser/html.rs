//! Zero-DOM, `#![forbid(unsafe_code)]` streaming HTML byte scanner for VTOP
//! pages.
//!
//! Operates directly on `&str` slices of the input without building a DOM tree
//! or compiling CSS selectors. Handles HTML5 tag/attribute syntax, comments,
//! `<script>`/`<style>` raw-text blocks, void elements, nested tables,
//! implicit closing of table/option/paragraph tags, and HTML entity decoding
//! without panicking on truncated or malformed markup.

use std::borrow::Cow;

pub use super::page::extract_javascript_var as js_var;
pub use first_text_node as first_text;

/// A tag-only token produced by [`Tags`].
#[derive(Debug, Clone, Copy)]
pub enum Tag<'a> {
    Start {
        name: &'a str,
        attrs: Attrs<'a>,
        /// Byte offset of `<`.
        start: usize,
        /// Byte offset immediately after `>`.
        after: usize,
    },
    End {
        name: &'a str,
        /// Byte offset of `</`.
        start: usize,
        /// Byte offset immediately after `>`.
        after: usize,
    },
}

/// Raw attribute slice of an HTML start tag, parsed lazily on lookup.
#[derive(Debug, Clone, Copy, Default)]
pub struct Attrs<'a> {
    raw: &'a str,
}

impl<'a> Attrs<'a> {
    #[inline]
    pub const fn new(raw: &'a str) -> Self {
        Self { raw }
    }

    #[inline]
    pub fn iter(self) -> AttrIter<'a> {
        AttrIter {
            raw: self.raw,
            bytes: self.raw.as_bytes(),
            pos: 0,
        }
    }

    /// Raw (undecoded) value of the first attribute whose name matches `name`
    /// ASCII case-insensitively.
    #[inline]
    pub fn get_raw(self, name: &str) -> Option<&'a str> {
        if self.raw.is_empty() {
            return None;
        }
        self.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }

    /// Entity-decoded value of the first attribute matching `name` ASCII
    /// case-insensitively. Borrows without allocating when no `&` is present.
    #[inline]
    pub fn get(self, name: &str) -> Option<Cow<'a, str>> {
        self.get_raw(name).map(decode_entities)
    }

    #[inline]
    pub fn has(self, name: &str) -> bool {
        self.get_raw(name).is_some()
    }

    #[inline]
    pub fn eq_attr(self, name: &str, value: &str) -> bool {
        self.get(name).as_deref() == Some(value)
    }

    /// True if the `class` attribute contains the exact whitespace-delimited
    /// token `class`.
    #[inline]
    pub fn has_class(self, class: &str) -> bool {
        let Some(raw) = self.get_raw("class") else {
            return false;
        };
        if !raw.contains('&') {
            return raw.split(is_html_space).any(|token| token == class);
        }
        decode_entities(raw)
            .split(is_html_space)
            .any(|token| token == class)
    }

    /// True if the `class` attribute contains every token in `classes`.
    #[inline]
    pub fn has_all_classes(self, classes: &[&str]) -> bool {
        let Some(val) = self.get("class") else {
            return false;
        };
        classes
            .iter()
            .all(|&needle| val.split(is_html_space).any(|token| token == needle))
    }
}

/// Iterator over `(name, raw_value)` pairs inside [`Attrs`].
pub struct AttrIter<'a> {
    raw: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Iterator for AttrIter<'a> {
    type Item = (&'a str, &'a str);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        while let Some(&b) = self.bytes.get(self.pos) {
            if is_html_space_byte(b) || matches!(b, b'/' | b'=' | b'>') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let name_start = self.pos;
        if name_start >= self.bytes.len() {
            return None;
        }
        while let Some(&b) = self.bytes.get(self.pos) {
            if is_html_space_byte(b) || b == b'=' || b == b'/' || b == b'>' {
                break;
            }
            self.pos += 1;
        }
        let name = self.raw.get(name_start..self.pos)?;

        while let Some(&b) = self.bytes.get(self.pos) {
            if is_html_space_byte(b) {
                self.pos += 1;
            } else {
                break;
            }
        }

        if self.bytes.get(self.pos) != Some(&b'=') {
            return Some((name, ""));
        }
        self.pos += 1;

        while let Some(&b) = self.bytes.get(self.pos) {
            if is_html_space_byte(b) {
                self.pos += 1;
            } else {
                break;
            }
        }

        let val = match self.bytes.get(self.pos).copied() {
            Some(quote @ (b'"' | b'\'')) => {
                self.pos += 1;
                let val_start = self.pos;
                if let Some(rel) = self.raw.get(self.pos..).and_then(|s| s.find(quote as char)) {
                    let val_end = self.pos + rel;
                    self.pos = val_end + 1;
                    self.raw.get(val_start..val_end).unwrap_or("")
                } else {
                    self.pos = self.bytes.len();
                    self.raw.get(val_start..).unwrap_or("")
                }
            }
            Some(_) => {
                let val_start = self.pos;
                while let Some(&b) = self.bytes.get(self.pos) {
                    if is_html_space_byte(b) || b == b'>' {
                        break;
                    }
                    self.pos += 1;
                }
                self.raw.get(val_start..self.pos).unwrap_or("")
            }
            None => "",
        };
        Some((name, val))
    }
}

/// Matched HTML element: tag name, raw attributes, inner HTML slice, and byte
/// offsets within the slice that was scanned.
#[derive(Debug, Clone, Copy)]
pub struct Element<'a> {
    pub attrs: Attrs<'a>,
    pub inner: &'a str,
    pub start: usize,
    pub end: usize,
}

/// Low-level shared markup scanner state used by both [`Tags`] and [`Tokens`].
struct Cursor<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    #[inline]
    const fn new(src: &'a str, pos: usize) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos,
        }
    }

    #[inline]
    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or("")
    }

    #[inline]
    fn skip_comment(&mut self) {
        let rest = self.rest();
        if rest.starts_with('>') {
            self.pos += 1;
            return;
        }
        if rest.starts_with("->") {
            self.pos += 2;
            return;
        }
        if let Some(rel) = rest.find("-->") {
            self.pos += rel + 3;
        } else {
            self.pos = self.src.len();
        }
    }

    #[inline]
    fn skip_until_gt(&mut self) {
        if let Some(rel) = self.rest().find('>') {
            self.pos += rel + 1;
        } else {
            self.pos = self.src.len();
        }
    }

    fn skip_raw_text(&mut self, tag: &str) {
        let tag_len = tag.len();
        while let Some(rel) = self.rest().find("</") {
            let close_start = self.pos + rel;
            let name_start = close_start + 2;
            let name_end = name_start + tag_len;
            if let Some(candidate) = self.src.get(name_start..name_end)
                && candidate.eq_ignore_ascii_case(tag)
                && matches!(
                    self.bytes.get(name_end).copied(),
                    Some(b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r' | b'\x0C') | None
                )
            {
                self.pos = name_end;
                self.skip_until_gt();
                return;
            }
            self.pos = name_start;
        }
        self.pos = self.src.len();
    }

    #[inline]
    fn scan_start_tag(&mut self, start: usize) -> Option<Tag<'a>> {
        let name_start = start + 1;
        let mut i = name_start;
        while let Some(&b) = self.bytes.get(i) {
            if is_html_space_byte(b) || b == b'>' || b == b'/' {
                break;
            }
            i += 1;
        }
        let name = self.src.get(name_start..i)?;

        // Fast path: `<tag>` with no attributes (most table/inline tags).
        if self.bytes.get(i) == Some(&b'>') {
            let after = i + 1;
            self.pos = after;
            if is_raw_text_tag(name) {
                self.skip_raw_text(name);
                return None;
            }
            return Some(Tag::Start {
                name,
                attrs: Attrs::new(""),
                start,
                after,
            });
        }

        self.scan_start_tag_with_attrs(start, name, i)
    }

    fn scan_start_tag_with_attrs(
        &mut self,
        start: usize,
        name: &'a str,
        attrs_start: usize,
    ) -> Option<Tag<'a>> {
        let mut i = attrs_start;
        let mut after_eq = false;
        let mut in_unquoted = false;
        let mut quote: u8 = 0;
        let mut last_non_space: Option<(usize, u8)> = None;
        while let Some(&b) = self.bytes.get(i) {
            if quote != 0 {
                if let Some(rel) = self.src.get(i..).and_then(|s| s.find(quote as char)) {
                    i += rel + 1;
                    quote = 0;
                    continue;
                }
                i = self.bytes.len();
                break;
            }
            if b == b'>' {
                break;
            }
            if in_unquoted {
                if is_html_space_byte(b) {
                    in_unquoted = false;
                }
                i += 1;
                continue;
            }
            if is_html_space_byte(b) {
                i += 1;
                continue;
            }
            if after_eq {
                after_eq = false;
                if b == b'"' || b == b'\'' {
                    quote = b;
                    last_non_space = None;
                } else {
                    in_unquoted = true;
                    last_non_space = None;
                }
                i += 1;
                continue;
            }
            if b == b'=' {
                after_eq = true;
                last_non_space = None;
                i += 1;
                continue;
            }
            last_non_space = Some((i, b));
            i += 1;
        }

        let attrs_end = match last_non_space {
            Some((slash_pos, b'/')) => slash_pos,
            _ => i,
        };
        let after = if self.bytes.get(i) == Some(&b'>') {
            i + 1
        } else {
            i
        };
        self.pos = after;

        if is_raw_text_tag(name) {
            self.skip_raw_text(name);
            return None;
        }

        let attrs_raw = self.src.get(attrs_start..attrs_end).unwrap_or("");
        Some(Tag::Start {
            name,
            attrs: Attrs::new(attrs_raw),
            start,
            after,
        })
    }

    #[inline]
    fn scan_end_tag(&mut self, start: usize) -> Option<Tag<'a>> {
        let name_start = start + 2;
        if !matches!(self.bytes.get(name_start), Some(b) if b.is_ascii_alphabetic()) {
            self.pos = name_start;
            self.skip_until_gt();
            return None;
        }
        let mut i = name_start;
        while let Some(&b) = self.bytes.get(i) {
            if b == b'>' {
                let name = self.src.get(name_start..i)?;
                let after = i + 1;
                self.pos = after;
                return Some(Tag::End { name, start, after });
            }
            if is_html_space_byte(b) || b == b'/' {
                break;
            }
            i += 1;
        }
        let name = self.src.get(name_start..i)?;
        self.pos = i;
        self.skip_until_gt();
        Some(Tag::End {
            name,
            start,
            after: self.pos,
        })
    }
}

/// Fast tag-only streaming scanner: jumps directly from `<` to `<` without
/// allocating or yielding text nodes.
pub struct Tags<'a> {
    cur: Cursor<'a>,
}

impl<'a> Tags<'a> {
    #[inline]
    pub const fn new(src: &'a str) -> Self {
        Self {
            cur: Cursor::new(src, 0),
        }
    }

    #[inline]
    pub(crate) fn from_offset(src: &'a str, pos: usize) -> Self {
        Self {
            cur: Cursor::new(src, pos.min(src.len())),
        }
    }

    #[inline]
    pub(crate) fn set_pos(&mut self, pos: usize) {
        self.cur.pos = pos.min(self.cur.src.len());
    }
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        while let Some(rel) = self.cur.rest().find('<') {
            let lt = self.cur.pos + rel;
            match self.cur.bytes.get(lt + 1).copied() {
                Some(b) if b.is_ascii_alphabetic() => {
                    if let Some(tag) = self.cur.scan_start_tag(lt) {
                        return Some(tag);
                    }
                }
                Some(b'/') => {
                    if let Some(tag) = self.cur.scan_end_tag(lt) {
                        return Some(tag);
                    }
                }
                Some(b'!') => {
                    if self.cur.src.get(lt..lt + 4) == Some("<!--") {
                        self.cur.pos = lt + 4;
                        self.cur.skip_comment();
                    } else {
                        self.cur.pos = lt + 2;
                        self.cur.skip_until_gt();
                    }
                }
                Some(b'?') => {
                    self.cur.pos = lt + 2;
                    self.cur.skip_until_gt();
                }
                _ => {
                    self.cur.pos = lt + 1;
                }
            }
        }
        self.cur.pos = self.cur.src.len();
        None
    }
}

/// Streaming iterator over raw text chunks outside tags, comments, and
/// `<script>`/`<style>` blocks.
struct TextChunks<'a> {
    cur: Cursor<'a>,
}

impl<'a> TextChunks<'a> {
    #[inline]
    const fn new(src: &'a str) -> Self {
        Self {
            cur: Cursor::new(src, 0),
        }
    }
}

impl<'a> Iterator for TextChunks<'a> {
    type Item = &'a str;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.cur.pos >= self.cur.src.len() {
                return None;
            }

            let text_start = self.cur.pos;
            while let Some(rel) = self.cur.rest().find('<') {
                let lt = self.cur.pos + rel;
                if is_markup_start(self.cur.bytes, lt) {
                    if lt > text_start {
                        self.cur.pos = lt;
                        return self.cur.src.get(text_start..lt);
                    }
                    break;
                }
                self.cur.pos = lt + 1;
            }

            if self.cur.pos > text_start || self.cur.bytes.get(self.cur.pos) != Some(&b'<') {
                self.cur.pos = self.cur.src.len();
                return self.cur.src.get(text_start..);
            }

            let lt = self.cur.pos;
            match self.cur.bytes.get(lt + 1).copied() {
                Some(b) if b.is_ascii_alphabetic() => {
                    // Only advancing cursor past markup; text extraction ignores tags.
                    let _ = self.cur.scan_start_tag(lt);
                }
                Some(b'/') => {
                    // Only advancing cursor past markup; text extraction ignores tags.
                    let _ = self.cur.scan_end_tag(lt);
                }
                Some(b'!') => {
                    if self.cur.src.get(lt..lt + 4) == Some("<!--") {
                        self.cur.pos = lt + 4;
                        self.cur.skip_comment();
                    } else {
                        self.cur.pos = lt + 2;
                        self.cur.skip_until_gt();
                    }
                }
                Some(b'?') => {
                    self.cur.pos = lt + 2;
                    self.cur.skip_until_gt();
                }
                _ => {
                    self.cur.pos = lt + 1;
                    return self.cur.src.get(lt..self.cur.pos);
                }
            }
        }
    }
}

#[inline]
fn is_markup_start(bytes: &[u8], lt: usize) -> bool {
    match bytes.get(lt + 1).copied() {
        Some(b) if b.is_ascii_alphabetic() => true,
        Some(b'!') | Some(b'?') => true,
        Some(b'/') => lt + 2 <= bytes.len(),
        _ => false,
    }
}

#[inline]
const fn is_html_space_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0C')
}

#[inline]
const fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C')
}

#[inline]
fn is_raw_text_tag(name: &str) -> bool {
    match name.len() {
        5 => name.eq_ignore_ascii_case("style"),
        6 => name.eq_ignore_ascii_case("script"),
        _ => false,
    }
}

#[inline]
fn is_tag2(name: &str, c0: u8, c1: u8) -> bool {
    let b = name.as_bytes();
    b.len() == 2
        && (b.first().copied().unwrap_or(0) | 0x20) == c0
        && (b.get(1).copied().unwrap_or(0) | 0x20) == c1
}

#[inline]
pub(crate) fn is_td(name: &str) -> bool {
    is_tag2(name, b't', b'd')
}

#[inline]
pub(crate) fn is_th(name: &str) -> bool {
    is_tag2(name, b't', b'h')
}

#[inline]
pub(crate) fn is_tr(name: &str) -> bool {
    is_tag2(name, b't', b'r')
}

#[inline]
pub(crate) fn is_table(name: &str) -> bool {
    name.len() == 5 && name.eq_ignore_ascii_case("table")
}

#[inline]
pub(crate) fn is_table_section_tag(name: &str) -> bool {
    name.len() == 5
        && (name.eq_ignore_ascii_case("tbody")
            || name.eq_ignore_ascii_case("thead")
            || name.eq_ignore_ascii_case("tfoot"))
}

fn is_void_tag(name: &str) -> bool {
    match name.len() {
        2 => is_tag2(name, b'b', b'r') || is_tag2(name, b'h', b'r'),
        3 => {
            name.eq_ignore_ascii_case("img")
                || name.eq_ignore_ascii_case("col")
                || name.eq_ignore_ascii_case("wbr")
        }
        4 => {
            name.eq_ignore_ascii_case("meta")
                || name.eq_ignore_ascii_case("link")
                || name.eq_ignore_ascii_case("area")
                || name.eq_ignore_ascii_case("base")
        }
        5 => {
            name.eq_ignore_ascii_case("input")
                || name.eq_ignore_ascii_case("embed")
                || name.eq_ignore_ascii_case("param")
                || name.eq_ignore_ascii_case("track")
        }
        6 => name.eq_ignore_ascii_case("source"),
        _ => false,
    }
}

/// Finds `(inner_end, element_end)` for an element whose start tag ended at
/// `after_open`. Honors nesting of same-name tags, nested `<table>` boundaries,
/// and HTML5 implicit closing rules for table/option/paragraph elements.
pub(crate) fn find_element_end(src: &str, tag: &str, after_open: usize) -> (usize, usize) {
    if is_void_tag(tag) {
        return (after_open, after_open);
    }

    let is_cell = is_td(tag) || is_th(tag);
    let is_row = is_tr(tag);
    let is_section = is_table_section_tag(tag);
    let is_option = tag.len() == 6 && tag.eq_ignore_ascii_case("option");
    let is_p = tag.len() == 1 && tag.eq_ignore_ascii_case("p");
    let track_table = is_cell || is_row || is_section;

    let mut depth = 0usize;
    let mut table_depth = 0usize;

    for tok in Tags::from_offset(src, after_open) {
        match tok {
            Tag::Start { name, start, .. } => {
                if track_table {
                    if is_table(name) {
                        table_depth += 1;
                        continue;
                    }
                    if table_depth > 0 {
                        continue;
                    }
                    if is_cell && is_cell_implicit_open_closer(name) {
                        return (start, start);
                    }
                    if is_row && is_tr_implicit_open_closer(name) {
                        return (start, start);
                    }
                    if is_section && is_table_section_tag(name) {
                        return (start, start);
                    }
                } else if is_option {
                    if name.eq_ignore_ascii_case("option") || name.eq_ignore_ascii_case("optgroup")
                    {
                        return (start, start);
                    }
                } else if is_p && is_p_implicit_open_closer(name) {
                    return (start, start);
                } else if name.len() == tag.len() && name.eq_ignore_ascii_case(tag) {
                    depth += 1;
                }
            }
            Tag::End { name, start, after } => {
                if track_table {
                    if is_table(name) {
                        if table_depth > 0 {
                            table_depth -= 1;
                            continue;
                        }
                        return (start, start);
                    }
                    if table_depth > 0 {
                        continue;
                    }
                    if name.len() == tag.len() && name.eq_ignore_ascii_case(tag) {
                        return (start, after);
                    }
                    if is_cell && is_cell_implicit_end_closer(name) {
                        return (start, start);
                    }
                    if is_row && is_table_section_tag(name) {
                        return (start, start);
                    }
                } else if is_option {
                    if name.eq_ignore_ascii_case("option") {
                        return (start, after);
                    }
                    if name.eq_ignore_ascii_case("optgroup") || name.eq_ignore_ascii_case("select")
                    {
                        return (start, start);
                    }
                } else if name.len() == tag.len() && name.eq_ignore_ascii_case(tag) {
                    if depth == 0 {
                        return (start, after);
                    }
                    depth -= 1;
                } else if is_p && is_p_implicit_end_closer(name) {
                    return (start, start);
                }
            }
        }
    }

    (src.len(), src.len())
}

#[inline]
fn is_cell_implicit_open_closer(name: &str) -> bool {
    is_td(name) || is_th(name) || is_tr(name) || is_table_section_tag(name)
}

#[inline]
fn is_cell_implicit_end_closer(name: &str) -> bool {
    is_tr(name) || is_table_section_tag(name)
}

#[inline]
fn is_tr_implicit_open_closer(name: &str) -> bool {
    is_tr(name) || is_table_section_tag(name)
}

fn is_p_implicit_open_closer(name: &str) -> bool {
    name.eq_ignore_ascii_case("p")
        || name.eq_ignore_ascii_case("div")
        || is_table(name)
        || is_tr(name)
        || is_td(name)
        || is_th(name)
        || name.eq_ignore_ascii_case("form")
        || name.eq_ignore_ascii_case("section")
        || name.eq_ignore_ascii_case("hr")
}

fn is_p_implicit_end_closer(name: &str) -> bool {
    name.eq_ignore_ascii_case("div")
        || is_td(name)
        || is_th(name)
        || is_tr(name)
        || is_table(name)
        || name.eq_ignore_ascii_case("section")
        || name.eq_ignore_ascii_case("form")
        || name.eq_ignore_ascii_case("body")
}

/// Visits matching elements in document order, skipping each matched element's
/// body after yielding it (fast single-pass for non-nested matches).
#[inline]
pub fn for_each_element<'a>(
    html: &'a str,
    mut pred: impl FnMut(&'a str, Attrs<'a>) -> bool,
    mut f: impl FnMut(Element<'a>),
) {
    let mut tags = Tags::new(html);
    while let Some(tok) = tags.next() {
        if let Tag::Start {
            name,
            attrs,
            start,
            after,
        } = tok
            && pred(name, attrs)
        {
            let (inner_end, elem_end) = find_element_end(html, name, after);
            let inner = html.get(after..inner_end).unwrap_or("");
            f(Element {
                attrs,
                inner,
                start,
                end: elem_end,
            });
            tags.set_pos(elem_end);
        }
    }
}

/// Like [`for_each_element`], stopping early when `f` returns `false`.
#[inline]
pub fn for_each_element_while<'a>(
    html: &'a str,
    mut pred: impl FnMut(&'a str, Attrs<'a>) -> bool,
    mut f: impl FnMut(Element<'a>) -> bool,
) {
    let mut tags = Tags::new(html);
    while let Some(tok) = tags.next() {
        if let Tag::Start {
            name,
            attrs,
            start,
            after,
        } = tok
            && pred(name, attrs)
        {
            let (inner_end, elem_end) = find_element_end(html, name, after);
            let inner = html.get(after..inner_end).unwrap_or("");
            if !f(Element {
                attrs,
                inner,
                start,
                end: elem_end,
            }) {
                break;
            }
            tags.set_pos(elem_end);
        }
    }
}

/// Visits matching elements in pre-order WITHOUT skipping matched element
/// bodies (needed when a matching element can contain another matching element,
/// such as nested `<span>`s or nested `<table>`s).
#[inline]
pub fn for_each_descendant<'a>(
    html: &'a str,
    mut pred: impl FnMut(&'a str, Attrs<'a>) -> bool,
    mut f: impl FnMut(Element<'a>),
) {
    for tok in Tags::new(html) {
        if let Tag::Start {
            name,
            attrs,
            start,
            after,
        } = tok
            && pred(name, attrs)
        {
            let (inner_end, elem_end) = find_element_end(html, name, after);
            let inner = html.get(after..inner_end).unwrap_or("");
            f(Element {
                attrs,
                inner,
                start,
                end: elem_end,
            });
        }
    }
}

/// Returns the first element matching `pred`.
#[inline]
pub fn find_first<'a>(
    html: &'a str,
    mut pred: impl FnMut(&'a str, Attrs<'a>) -> bool,
) -> Option<Element<'a>> {
    for tok in Tags::new(html) {
        if let Tag::Start {
            name,
            attrs,
            start,
            after,
        } = tok
            && pred(name, attrs)
        {
            let (inner_end, elem_end) = find_element_end(html, name, after);
            let inner = html.get(after..inner_end).unwrap_or("");
            return Some(Element {
                attrs,
                inner,
                start,
                end: elem_end,
            });
        }
    }
    None
}

/// Non-overlapping matches in document order, like [`for_each_element`].
pub fn find_all<'a>(
    html: &'a str,
    pred: impl FnMut(&'a str, Attrs<'a>) -> bool,
) -> Vec<Element<'a>> {
    let mut matches = Vec::new();
    for_each_element(html, pred, |element| matches.push(element));
    matches
}

/// Outer tables. Call again on a table's inner HTML for nested tables.
pub fn tables(html: &str) -> Vec<Element<'_>> {
    find_all(html, |name, _| is_table(name))
}

/// A table row with its cells' inner HTML, including any nested markup.
pub struct Row<'a> {
    pub attrs: Attrs<'a>,
    pub cells: Vec<&'a str>,
    pub is_th_only: bool,
}

/// Rows containing data cells, omitting header cells.
pub fn rows(html: &str) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    for_each_row_cells(html, |attrs, cells| {
        if !cells.is_empty() {
            rows.push(Row {
                attrs,
                cells: cells.to_vec(),
                is_th_only: false,
            });
        }
    });
    rows
}

/// All rows, including headers.
pub fn rows_all(html: &str) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    for_each_row_all_cells(html, |attrs, cells, is_th_only| {
        rows.push(Row {
            attrs,
            cells: cells.to_vec(),
            is_th_only,
        });
    });
    rows
}

/// Small stack-backed cell buffer avoiding heap allocation for all normal
/// VTOP table rows (<= 16 cells).
struct CellBuf<'a> {
    inline: [&'a str; 16],
    len: usize,
    overflow: Vec<&'a str>,
}

impl<'a> CellBuf<'a> {
    #[inline]
    const fn new() -> Self {
        Self {
            inline: [""; 16],
            len: 0,
            overflow: Vec::new(),
        }
    }

    #[inline]
    fn clear(&mut self) {
        self.len = 0;
        self.overflow.clear();
    }

    #[inline]
    fn push(&mut self, cell: &'a str) {
        if !self.overflow.is_empty() {
            self.overflow.push(cell);
            return;
        }
        if let Some(slot) = self.inline.get_mut(self.len) {
            *slot = cell;
            self.len += 1;
        } else {
            self.overflow.reserve(self.inline.len() * 2);
            self.overflow.extend_from_slice(&self.inline);
            self.overflow.push(cell);
        }
    }

    #[inline]
    fn as_slice(&self) -> &[&'a str] {
        if !self.overflow.is_empty() {
            &self.overflow
        } else {
            self.inline.get(..self.len).unwrap_or(&[])
        }
    }
}

/// Single-pass streaming table-row scanner over both `<td>` and `<th>` cells.
///
/// Walks `html` once, invoking `f(row_attrs, &cells, is_th_only)` for every
/// `<tr>` at table depth 0 (`is_th_only` is `true` when the row has `<th>`
/// cells and no `<td>` cells). Nested `<table>`s stay intact inside their
/// enclosing cell slice.
#[inline]
pub fn for_each_row_all_cells<'a>(html: &'a str, mut f: impl FnMut(Attrs<'a>, &[&'a str], bool)) {
    let mut cells = CellBuf::new();
    let mut in_row = false;
    let mut row_attrs = Attrs::default();
    let mut cell_start: Option<usize> = None;
    let mut cell_is_th = false;
    let mut has_th = false;
    let mut has_td = false;
    let mut nested_table = 0usize;

    for tok in Tags::new(html) {
        match tok {
            Tag::Start {
                name,
                attrs,
                start,
                after,
            } => {
                if !in_row {
                    if is_tr(name) {
                        in_row = true;
                        row_attrs = attrs;
                        cells.clear();
                        cell_start = None;
                        cell_is_th = false;
                        has_th = false;
                        has_td = false;
                        nested_table = 0;
                    }
                    continue;
                }
                match name.len() {
                    2 if nested_table == 0 => {
                        if is_td(name) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            cell_start = Some(after);
                            cell_is_th = false;
                            has_td = true;
                        } else if is_th(name) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            cell_start = Some(after);
                            cell_is_th = true;
                            has_th = true;
                        } else if is_tr(name) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice(), has_th && !has_td);
                            row_attrs = attrs;
                            cells.clear();
                            cell_is_th = false;
                            has_th = false;
                            has_td = false;
                        }
                    }
                    5 => {
                        if is_table(name) {
                            nested_table += 1;
                        } else if nested_table == 0 && is_table_section_tag(name) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice(), has_th && !has_td);
                            in_row = false;
                        }
                    }
                    _ => {}
                }
            }
            Tag::End { name, start, .. } => {
                if !in_row {
                    continue;
                }
                match name.len() {
                    2 if nested_table == 0 => {
                        if (is_td(name) && !cell_is_th) || (is_th(name) && cell_is_th) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                        } else if is_tr(name) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice(), has_th && !has_td);
                            in_row = false;
                        }
                    }
                    5 => {
                        if is_table(name) {
                            if nested_table > 0 {
                                nested_table -= 1;
                            } else {
                                if let Some(s) = cell_start.take() {
                                    cells.push(html.get(s..start).unwrap_or(""));
                                }
                                f(row_attrs, cells.as_slice(), has_th && !has_td);
                                in_row = false;
                            }
                        } else if nested_table == 0 && is_table_section_tag(name) {
                            if let Some(s) = cell_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice(), has_th && !has_td);
                            in_row = false;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if in_row {
        if let Some(s) = cell_start.take() {
            cells.push(html.get(s..html.len()).unwrap_or(""));
        }
        f(row_attrs, cells.as_slice(), has_th && !has_td);
    }
}

/// Normalizes a table header cell's HTML into a lower-cased, whitespace-collapsed
/// string with trailing `.` and `:` stripped (e.g. `"Sl.No."` -> `"sl.no"`).
pub fn normalize_header(raw_html: &str) -> String {
    let text = word_text_cow(raw_html);
    text.trim()
        .trim_end_matches(['.', ':'])
        .trim()
        .to_ascii_lowercase()
}

/// Finds a column index in normalized `headers` by trying `exact` matches first,
/// then `contains` substring matches.
pub fn find_header(headers: &[String], exact: &[&str], contains: &[&str]) -> Option<usize> {
    if let Some(pos) = headers
        .iter()
        .position(|h| exact.iter().any(|alias| h == alias))
    {
        return Some(pos);
    }
    headers
        .iter()
        .position(|h| contains.iter().any(|needle| h.contains(needle)))
}

/// Extracts the argument list of a JS function call such as
/// `processViewAttendanceDetail('AP2026271','22BCE0000','C1','ETH')`,
/// decoding HTML entities first and respecting single/double quotes so commas
/// elsewhere in the attribute or HTML never shift arguments.
pub fn js_call_args(text: &str, fn_name: &str) -> Option<Vec<String>> {
    let decoded = decode_entities(text);
    let needle_owned;
    let needle = if fn_name.ends_with('(') {
        fn_name
    } else {
        needle_owned = format!("{fn_name}(");
        &needle_owned
    };
    let (_, after) = decoded.split_once(needle)?;
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut closed = false;

    for ch in after.chars() {
        if let Some(q) = quote {
            if escaped {
                cur.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            ',' => {
                args.push(cur.trim().to_owned());
                cur.clear();
            }
            ')' => {
                let tail = cur.trim();
                if !tail.is_empty() || !args.is_empty() {
                    args.push(tail.to_owned());
                }
                closed = true;
                break;
            }
            _ => cur.push(ch),
        }
    }

    closed.then_some(args)
}

/// Single-pass streaming table-row scanner.
///
/// Walks `html` once, invoking `f(row_attrs, &td_cells)` for every `<tr>` at
/// table depth 0 (nested `<table>`s inside a `<td>` stay intact inside that
/// `<td>`'s slice). Zero heap allocations for rows up to 24 cells.
#[inline]
pub fn for_each_row_cells<'a>(html: &'a str, mut f: impl FnMut(Attrs<'a>, &[&'a str])) {
    let mut cells = CellBuf::new();
    let mut in_row = false;
    let mut row_attrs = Attrs::default();
    let mut td_start: Option<usize> = None;
    let mut nested_table = 0usize;

    for tok in Tags::new(html) {
        match tok {
            Tag::Start {
                name,
                attrs,
                start,
                after,
            } => {
                if !in_row {
                    if is_tr(name) {
                        in_row = true;
                        row_attrs = attrs;
                        cells.clear();
                        td_start = None;
                        nested_table = 0;
                    }
                    continue;
                }
                match name.len() {
                    2 if nested_table == 0 => {
                        if is_td(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            td_start = Some(after);
                        } else if is_th(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                        } else if is_tr(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice());
                            row_attrs = attrs;
                            cells.clear();
                        }
                    }
                    5 => {
                        if is_table(name) {
                            nested_table += 1;
                        } else if nested_table == 0 && is_table_section_tag(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice());
                            in_row = false;
                        }
                    }
                    _ => {}
                }
            }
            Tag::End { name, start, .. } => {
                if !in_row {
                    continue;
                }
                match name.len() {
                    2 if nested_table == 0 => {
                        if is_td(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                        } else if is_tr(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice());
                            in_row = false;
                        }
                    }
                    5 => {
                        if is_table(name) {
                            if nested_table > 0 {
                                nested_table -= 1;
                            } else {
                                if let Some(s) = td_start.take() {
                                    cells.push(html.get(s..start).unwrap_or(""));
                                }
                                f(row_attrs, cells.as_slice());
                                in_row = false;
                            }
                        } else if nested_table == 0 && is_table_section_tag(name) {
                            if let Some(s) = td_start.take() {
                                cells.push(html.get(s..start).unwrap_or(""));
                            }
                            f(row_attrs, cells.as_slice());
                            in_row = false;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if in_row {
        if let Some(s) = td_start.take() {
            cells.push(html.get(s..html.len()).unwrap_or(""));
        }
        f(row_attrs, cells.as_slice());
    }
}

/// Decodes HTML character references in `input`. Returns `Cow::Borrowed`
/// without allocating when no `&` is present.
#[inline]
pub fn decode_entities(input: &str) -> Cow<'_, str> {
    if !input.contains('&') {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    push_decoded_entities(input, &mut out);
    Cow::Owned(out)
}

/// Appends `input` with HTML character references decoded into `out`.
pub(crate) fn push_decoded_entities(input: &str, out: &mut String) {
    let mut pos = 0;
    while let Some(rest) = input.get(pos..) {
        let Some(rel_amp) = rest.find('&') else {
            out.push_str(rest);
            return;
        };
        if let Some(prefix) = rest.get(..rel_amp) {
            out.push_str(prefix);
        }
        let amp = pos + rel_amp;
        let after_amp = amp + 1;
        let bytes = input.as_bytes();
        let limit = (after_amp + 12).min(bytes.len());
        let mut semi = None;
        let mut i = after_amp;
        while i < limit {
            match bytes.get(i).copied() {
                Some(b';') => {
                    semi = Some(i);
                    break;
                }
                Some(b'&' | b'<' | b' ' | b'\t' | b'\n' | b'\r') | None => break,
                Some(_) => i += 1,
            }
        }
        if let Some(semi_idx) = semi
            && let Some(entity) = input.get(after_amp..semi_idx)
            && let Some(decoded) = decode_entity_body(entity)
        {
            out.push(decoded);
            pos = semi_idx + 1;
            continue;
        }
        out.push('&');
        pos = after_amp;
    }
}

fn decode_entity_body(entity: &str) -> Option<char> {
    if let Some(rest) = entity.strip_prefix('#') {
        let code = if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
            if hex.is_empty() {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()?
        } else {
            if rest.is_empty() {
                return None;
            }
            rest.parse::<u32>().ok()?
        };
        return Some(html5_numeric_char(code));
    }

    match entity {
        "amp" | "AMP" => Some('&'),
        "lt" | "LT" => Some('<'),
        "gt" | "GT" => Some('>'),
        "quot" | "QUOT" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        "ndash" => Some('\u{2013}'),
        "mdash" => Some('\u{2014}'),
        "lsquo" => Some('\u{2018}'),
        "rsquo" => Some('\u{2019}'),
        "ldquo" => Some('\u{201C}'),
        "rdquo" => Some('\u{201D}'),
        "bull" => Some('\u{2022}'),
        "hellip" => Some('\u{2026}'),
        "copy" | "COPY" => Some('\u{00A9}'),
        "reg" | "REG" => Some('\u{00AE}'),
        "trade" => Some('\u{2122}'),
        "times" => Some('\u{00D7}'),
        "divide" => Some('\u{00F7}'),
        "plusmn" => Some('\u{00B1}'),
        "deg" => Some('\u{00B0}'),
        "laquo" => Some('\u{00AB}'),
        "raquo" => Some('\u{00BB}'),
        "shy" => Some('\u{00AD}'),
        "ensp" => Some('\u{2002}'),
        "emsp" => Some('\u{2003}'),
        "thinsp" => Some('\u{2009}'),
        "zwnj" => Some('\u{200C}'),
        "zwj" => Some('\u{200D}'),
        "lrm" => Some('\u{200E}'),
        "rlm" => Some('\u{200F}'),
        _ => None,
    }
}

fn html5_numeric_char(code: u32) -> char {
    match code {
        0 => '\u{FFFD}',
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        _ => char::from_u32(code).unwrap_or('\u{FFFD}'),
    }
}

/// Fast decimal conversion for small row/column indices without `core::fmt`.
#[inline]
pub(crate) fn small_uint_string(n: usize) -> String {
    const TABLE: [&str; 33] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
        "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31",
        "32",
    ];
    if let Some(&s) = TABLE.get(n) {
        s.to_owned()
    } else {
        n.to_string()
    }
}

/// The inner HTML's text with ends trimmed and every `\t` and `\n` removed
/// (inner spaces are preserved), borrowing without allocating when clean.
#[inline]
pub fn compact_text_cow(inner_html: &str) -> Cow<'_, str> {
    let trimmed = inner_html.trim();
    let bytes = trimmed.as_bytes();
    let mut has_tab_nl = false;
    for &b in bytes {
        match b {
            b'<' | b'&' => return compact_text_slow_cow(trimmed),
            b'\t' | b'\n' => has_tab_nl = true,
            _ => {}
        }
    }
    if !has_tab_nl {
        return Cow::Borrowed(trimmed);
    }
    Cow::Owned(strip_tab_nl(trimmed))
}

/// Copies `s` into a single `String` omitting `\t` and `\n`.
fn strip_tab_nl(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = 0;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if b == b'\t' || b == b'\n' {
            if let Some(chunk) = s.get(start..i) {
                out.push_str(chunk);
            }
            start = i + 1;
        }
    }
    if let Some(tail) = s.get(start..) {
        out.push_str(tail);
    }
    out
}

/// The inner HTML's text with ends trimmed and every `\t` and `\n` removed
/// (inner spaces are preserved).
#[inline]
pub fn compact_text(inner_html: &str) -> String {
    compact_text_cow(inner_html).into_owned()
}

fn compact_text_slow_cow(inner_html: &str) -> Cow<'_, str> {
    let mut chunks = TextChunks::new(inner_html);
    let Some(first) = chunks.next() else {
        return Cow::Borrowed("");
    };
    let Some(second) = chunks.next() else {
        // Common case: single text node wrapped in tags like `<p>...</p>` or `<span>...</span>`.
        let t = first.trim();
        let bytes = t.as_bytes();
        let mut has_amp = false;
        let mut has_tab_nl = false;
        for &b in bytes {
            if b == b'&' {
                has_amp = true;
                break;
            }
            if b == b'\t' || b == b'\n' {
                has_tab_nl = true;
            }
        }
        if !has_amp {
            if !has_tab_nl {
                return Cow::Borrowed(t);
            }
            return Cow::Owned(strip_tab_nl(t));
        }
        let mut out = String::with_capacity(t.len());
        push_decoded_entities_no_tab_nl(t, &mut out);
        trim_string_in_place(&mut out);
        return Cow::Owned(out);
    };

    let mut out = String::with_capacity(inner_html.len().min(128));
    push_chunk_compact(first, &mut out);
    push_chunk_compact(second, &mut out);
    for t in chunks {
        push_chunk_compact(t, &mut out);
    }
    trim_string_in_place(&mut out);
    Cow::Owned(out)
}

#[inline]
fn push_chunk_compact(chunk: &str, out: &mut String) {
    if chunk.contains('&') {
        push_decoded_entities_no_tab_nl(chunk, out);
        return;
    }
    let mut start = 0;
    for (i, &b) in chunk.as_bytes().iter().enumerate() {
        if b == b'\t' || b == b'\n' {
            if let Some(part) = chunk.get(start..i) {
                out.push_str(part);
            }
            start = i + 1;
        }
    }
    if let Some(tail) = chunk.get(start..) {
        out.push_str(tail);
    }
}

fn push_decoded_entities_no_tab_nl(input: &str, out: &mut String) {
    let mut pos = 0;
    while let Some(rest) = input.get(pos..) {
        let Some(rel_amp) = rest.find('&') else {
            push_no_tab_nl(rest, out);
            return;
        };
        if let Some(prefix) = rest.get(..rel_amp) {
            push_no_tab_nl(prefix, out);
        }
        let amp = pos + rel_amp;
        let after_amp = amp + 1;
        let bytes = input.as_bytes();
        let limit = (after_amp + 12).min(bytes.len());
        let mut semi = None;
        let mut i = after_amp;
        while i < limit {
            match bytes.get(i).copied() {
                Some(b';') => {
                    semi = Some(i);
                    break;
                }
                Some(b'&' | b'<' | b' ' | b'\t' | b'\n' | b'\r') | None => break,
                Some(_) => i += 1,
            }
        }
        if let Some(semi_idx) = semi
            && let Some(entity) = input.get(after_amp..semi_idx)
            && let Some(decoded) = decode_entity_body(entity)
        {
            if decoded != '\t' && decoded != '\n' {
                out.push(decoded);
            }
            pos = semi_idx + 1;
            continue;
        }
        out.push('&');
        pos = after_amp;
    }
}

#[inline]
fn push_no_tab_nl(s: &str, out: &mut String) {
    let mut start = 0;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if b == b'\t' || b == b'\n' {
            if let Some(part) = s.get(start..i) {
                out.push_str(part);
            }
            start = i + 1;
        }
    }
    if let Some(tail) = s.get(start..) {
        out.push_str(tail);
    }
}

#[inline]
fn trim_string_in_place(s: &mut String) {
    let trimmed_end = s.trim_end().len();
    s.truncate(trimmed_end);
    let trimmed_start = s.len() - s.trim_start().len();
    if trimmed_start > 0 {
        s.drain(..trimmed_start);
    }
}

/// [`compact_text`] for an optional cell slice; missing is empty.
#[inline]
pub(crate) fn compact_cell(cell: Option<&&str>) -> String {
    cell.map_or_default(|s| compact_text(s))
}

/// The inner HTML's text with all whitespace runs collapsed to one space,
/// borrowing without allocating when already clean ASCII.
#[inline]
pub fn word_text_cow(inner_html: &str) -> Cow<'_, str> {
    let trimmed = inner_html.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return Cow::Borrowed("");
    }
    if is_clean_plain_words(bytes) {
        return Cow::Borrowed(trimmed);
    }
    if !bytes.iter().any(|&b| b == b'<' || b == b'&') {
        return Cow::Owned(collapse_whitespace_slow(trimmed));
    }
    word_text_slow_cow(trimmed)
}

/// The inner HTML's text with all whitespace runs collapsed to one space
/// (matching `element.text().flat_map(str::split_whitespace).join(" ")`).
#[inline]
pub fn word_text(inner_html: &str) -> String {
    word_text_cow(inner_html).into_owned()
}

fn word_text_slow_cow(inner_html: &str) -> Cow<'_, str> {
    let mut chunks = TextChunks::new(inner_html);
    let Some(first) = chunks.next() else {
        return Cow::Borrowed("");
    };
    let second = chunks.next();
    if second.is_none() {
        let t = first.trim();
        if t.is_empty() {
            return Cow::Borrowed("");
        }
        if is_clean_plain_words(t.as_bytes()) {
            return Cow::Borrowed(t);
        }
        if !t.contains('&') {
            return Cow::Owned(collapse_whitespace_slow(t));
        }
    }

    let mut out = String::with_capacity(inner_html.len().min(128));
    let mut scratch = String::new();
    let mut push_chunk = |t: &str| {
        let text = if t.contains('&') {
            scratch.clear();
            push_decoded_entities(t, &mut scratch);
            scratch.as_str()
        } else {
            t
        };
        for word in text.split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
    };
    push_chunk(first);
    if let Some(s) = second {
        push_chunk(s);
        for t in chunks {
            push_chunk(t);
        }
    }
    Cow::Owned(out)
}

/// [`word_text`] for an optional cell slice; missing is empty.
#[inline]
pub(crate) fn word_cell(cell: Option<&&str>) -> String {
    cell.map_or_default(|s| word_text(s))
}

/// The last whitespace-separated word across text nodes of `inner_html`.
#[inline]
pub(crate) fn last_word(inner_html: &str) -> String {
    if !inner_html.contains('<') && !inner_html.contains('&') {
        return inner_html
            .split_whitespace()
            .last()
            .unwrap_or("")
            .to_owned();
    }
    let mut last = String::new();
    let mut scratch = String::new();
    for t in TextChunks::new(inner_html) {
        let text = if t.contains('&') {
            scratch.clear();
            push_decoded_entities(t, &mut scratch);
            scratch.as_str()
        } else {
            t
        };
        if let Some(word) = text.split_whitespace().last() {
            last.clear();
            last.push_str(word);
        }
    }
    last
}

/// First decoded text node inside `inner_html`, or `None` if empty.
#[inline]
pub fn first_text_node(inner_html: &str) -> Option<String> {
    if inner_html.is_empty() {
        return None;
    }
    if !inner_html.contains('<') && !inner_html.contains('&') {
        return Some(inner_html.to_owned());
    }
    TextChunks::new(inner_html)
        .next()
        .map(|t| decode_entities(t).into_owned())
}

/// Collapses runs of whitespace in a plain string (no tags/entities) to a
/// single space.
#[inline]
pub fn collapse_whitespace(s: &str) -> String {
    if is_single_spaced_ascii(s.as_bytes()) {
        return s.to_owned();
    }
    collapse_whitespace_slow(s)
}

fn collapse_whitespace_slow(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// True if `bytes` is already normalized single-spaced printable ASCII with
/// no `<` or `&` characters (so `word_text_cow` can borrow directly).
#[inline]
fn is_clean_plain_words(bytes: &[u8]) -> bool {
    let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
        return true;
    };
    if first <= b' ' || first > 0x7E || last <= b' ' || last > 0x7E {
        return false;
    }
    let mut prev_space = false;
    for &b in bytes {
        if b == b' ' {
            if prev_space {
                return false;
            }
            prev_space = true;
        } else if b > b' ' && b <= 0x7E && b != b'<' && b != b'&' {
            prev_space = false;
        } else {
            return false;
        }
    }
    true
}

#[inline]
fn is_single_spaced_ascii(bytes: &[u8]) -> bool {
    let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
        return true;
    };
    if !(0x21..=0x7E).contains(&first) || !(0x21..=0x7E).contains(&last) {
        return false;
    }
    let mut prev_space = false;
    for &b in bytes {
        if b == b' ' {
            if prev_space {
                return false;
            }
            prev_space = true;
        } else if (0x21..=0x7E).contains(&b) {
            prev_space = false;
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_named_decimal_and_hex_entities() {
        assert_eq!(
            decode_entities("A &amp; B &lt; C &gt; D &quot;E&quot; &#39;F&#x27;"),
            "A & B < C > D \"E\" 'F'"
        );
        assert_eq!(decode_entities("PROGRAM & BRANCH:"), "PROGRAM & BRANCH:");
        assert_eq!(
            decode_entities("&nbsp;hello&nbsp;"),
            "\u{00A0}hello\u{00A0}"
        );
        assert_eq!(decode_entities("plain text"), "plain text");
        assert!(matches!(decode_entities("plain"), Cow::Borrowed(_)));
        assert_eq!(decode_entities("&&&amp;&#0;"), "&&&\u{FFFD}");
    }

    #[test]
    fn skips_comments_and_scripts() {
        let html = r#"<!-- <option value="21">21</option> -->
            <script>var s = "<tr><td>fake</td></tr>"; if (a < b && c > d) {}</script>
            <style>.a > .b { color: red; }</style>
            <option value="20">20</option>"#;
        let mut values = Vec::new();
        for_each_element(
            html,
            |tag, _| tag.eq_ignore_ascii_case("option"),
            |el| {
                if let Some(v) = el.attrs.get("value") {
                    values.push(v.into_owned());
                }
            },
        );
        assert_eq!(values, vec!["20"]);
    }

    #[test]
    fn parses_quoted_unquoted_and_boolean_attributes() {
        let el = find_first(
            r#"<input type=hidden name="a>b" data-bookingId='L1' readonly disabled value="ok" />"#,
            |tag, _| tag.eq_ignore_ascii_case("input"),
        )
        .expect("input");
        assert_eq!(el.attrs.get("type").as_deref(), Some("hidden"));
        assert_eq!(el.attrs.get("name").as_deref(), Some("a>b"));
        assert_eq!(el.attrs.get("data-bookingid").as_deref(), Some("L1"));
        assert!(el.attrs.has("readonly"));
        assert!(el.attrs.has("DISABLED"));
        assert_eq!(el.attrs.get("value").as_deref(), Some("ok"));
        let malformed = format!("{} id=ok", "=".repeat(100_000));
        assert_eq!(Attrs::new(&malformed).get_raw("id"), Some("ok"));
    }

    #[test]
    fn handles_nested_tables_and_unclosed_cells() {
        let html = r#"<table>
            <tr class="outer"><td>A<td>B
            <tr class="outer"><td colspan="2"><table><tr><td>inner1</td><td>inner2</td></tr></table></td></tr>
        </table>"#;
        let mut rows = Vec::new();
        for_each_row_cells(html, |attrs, cells| {
            rows.push((attrs.has_class("outer"), cells.len(), cells.to_vec()));
        });
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, 2);
        assert_eq!(compact_text(rows[0].2[0]), "A");
        assert_eq!(compact_text(rows[0].2[1]), "B");
        assert_eq!(rows[1].1, 1);
        assert!(rows[1].2[0].contains("inner1"));
    }

    #[test]
    fn row_all_cells_and_header_helpers() {
        let html = r#"<table>
            <thead><tr><th>Sl.No.</th><th>Course Code:</th><th>Faculty Detail</th></tr></thead>
            <tbody><tr><td>1</td><td>CSE1001</td><td>Dr. A</td></tr></tbody>
        </table>"#;
        let mut seen = Vec::new();
        for_each_row_all_cells(html, |_, cells, is_th_only| {
            let norm: Vec<String> = cells.iter().map(|c| normalize_header(c)).collect();
            seen.push((is_th_only, norm));
        });
        assert_eq!(seen.len(), 2);
        assert!(seen[0].0);
        assert_eq!(seen[0].1, vec!["sl.no", "course code", "faculty detail"]);
        assert!(!seen[1].0);
        assert_eq!(find_header(&seen[0].1, &["course code"], &[]), Some(1));
        assert_eq!(find_header(&seen[0].1, &["faculty"], &["faculty"]), Some(2));
        assert_eq!(find_header(&seen[0].1, &["missing"], &["absent"]), None);
    }

    #[test]
    fn js_call_args_ignores_commas_outside_and_inside_quotes() {
        let html = r#"<a title="a, b, c" onclick="javascript:processViewAttendanceDetail(&#39;AP2026&#39;, &#39;22BCE&#39;, &#39;C1&#39;, &#39;ETH&#39;);">View</a>"#;
        assert_eq!(
            js_call_args(html, "processViewAttendanceDetail"),
            Some(vec![
                "AP2026".to_string(),
                "22BCE".to_string(),
                "C1".to_string(),
                "ETH".to_string(),
            ])
        );
        assert_eq!(
            js_call_args(r#"foo("a, b", 'c)d')"#, "foo("),
            Some(vec!["a, b".to_string(), "c)d".to_string()])
        );
        assert_eq!(js_call_args("no call here", "foo"), None);
    }

    #[test]
    fn survives_adversarial_and_utf8_fragments() {
        let inputs = [
            "",
            "<",
            "</",
            "<!--",
            "<!-->",
            "<!--->",
            "<script",
            "<script></scr",
            "<div a=\"unclosed",
            "<div a='unclosed",
            "<div a=foo'bar>ok</div>",
            "<tr\u{00E9}><td\u{2603}>hi</td></tr>",
            "&&&&&&&#xZZZZ;&#999999999999;",
            "<td>< 50</td>",
        ];
        for input in inputs {
            let _ = compact_text(input);
            let _ = word_text(input);
            for_each_row_cells(input, |_, cells| {
                for c in cells {
                    let _ = word_text(c);
                }
            });
        }
    }
}
