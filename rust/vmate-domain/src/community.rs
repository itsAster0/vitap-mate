//! Community projects page: reads the server's public page into rows ready to draw.
//!
//! One reader serves the kept copy, a fresh answer and a draft, so all three follow the same
//! rules. Every project is read from its own `Value`, so one bad project can't fail the page.

use std::collections::HashSet;

use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::client_config::sanitize_https_url;
use crate::guides::GuideError;

const SCHEMA: i64 = 1;
const DEFAULT_TITLE: &str = "Community projects";
// Above the server's own limits so it can raise them without an app update.
const MAX_PROJECTS: usize = 100;
const MAX_SECTIONS: usize = 20;
const MAX_NAME: usize = 60;
const MAX_DESCRIPTION: usize = 600;
const MAX_LINK: usize = 500;
const MAX_MORE: usize = 5;
const MAX_ICON: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CommunityPage {
    pub title: String,
    pub top: Option<CommunityProject>,
    pub sections: Vec<CommunitySection>,
    pub apply: Option<CommunityApply>,
    pub show_on_more: bool,
    /// Top first, then page order, at most 5; empty when the card is off.
    pub more: Vec<CommunityProject>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CommunitySection {
    pub title: Option<String>,
    pub rows: Vec<CommunityRow>,
}

/// One project is drawn wide, two are drawn as picture cards.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CommunityRow {
    pub projects: Vec<CommunityProject>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CommunityApply {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CommunityProject {
    pub id: String,
    pub name: String,
    pub maker: String,
    pub description: String,
    pub kind_label: String,
    pub open_label: String,
    pub url: String,
    /// Tracked redirect URL (`/c/<id>`) to open in the browser; falls back to `url` when absent.
    pub open_url: String,
    pub host: String,
    pub source_url: Option<String>,
    /// Tracked redirect URL (`/c/<id>/source`) for `source_url`; falls back to `source_url`.
    pub source_open_url: Option<String>,
    pub icon: Option<String>,
    pub initial: String,
    pub variant: i32,
    /// `0xRRGGBB`; `None` means theme colours.
    pub tint: Option<u32>,
    pub upvotes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct CommunityUpvoteResult {
    pub upvoted: bool,
    pub upvotes: u32,
}

/// The host (with any port) of an `https` link, or `None` when it has none or carries a user name.
pub fn host_of(url: &str) -> Option<&str> {
    let host = url
        .strip_prefix("https://")?
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    (!host.is_empty() && !host.contains('@')).then_some(host)
}

pub fn read(raw: &Value, now: i64) -> Result<CommunityPage, GuideError> {
    let page = raw.as_object().ok_or(GuideError::Unreachable)?;
    match page.get("schema").and_then(Value::as_i64) {
        Some(SCHEMA) => {}
        Some(_) => return Err(GuideError::NeedsUpdate),
        None => return Err(GuideError::Unreachable),
    }
    let raw_sections = page
        .get("sections")
        .and_then(Value::as_array)
        .ok_or(GuideError::Unreachable)?;

    let mut seen = HashSet::new();
    let top = page
        .get("top")
        .and_then(|v| read_project(v, now, &mut seen, 0));
    let mut kept = usize::from(top.is_some());

    let mut sections = Vec::new();
    for raw_section in raw_sections {
        if sections.len() == MAX_SECTIONS {
            break;
        }
        let Some(section) = raw_section.as_object() else {
            continue;
        };
        let mut projects = Vec::new();
        for raw_project in section
            .get("projects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(project) = read_project(raw_project, now, &mut seen, kept) {
                kept += 1;
                projects.push((project, is_wide(raw_project)));
            }
        }
        if projects.is_empty() {
            continue;
        }
        sections.push(CommunitySection {
            title: section
                .get("title")
                .and_then(Value::as_str)
                .map(|t| clean(t, MAX_NAME, false))
                .filter(|t| !t.is_empty()),
            rows: pair_up(projects),
        });
    }

    let show_on_more = page
        .get("showOnMore")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let more = if show_on_more {
        top.iter()
            .chain(
                sections
                    .iter()
                    .flat_map(|s| &s.rows)
                    .flat_map(|r| &r.projects),
            )
            .take(MAX_MORE)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let title = page
        .get("title")
        .and_then(Value::as_str)
        .map(|t| clean(t, MAX_NAME, false))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| DEFAULT_TITLE.to_owned());

    Ok(CommunityPage {
        title,
        top,
        sections,
        apply: read_apply(page.get("apply")),
        show_on_more,
        more,
    })
}

fn read_apply(raw: Option<&Value>) -> Option<CommunityApply> {
    let apply = raw?.as_object()?;
    if apply.get("open").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let text = |key: &str, max: usize| {
        apply
            .get(key)
            .and_then(Value::as_str)
            .map(|t| clean(t, max, false))
            .unwrap_or_default()
    };
    let title = text("title", MAX_NAME);
    (!title.is_empty()).then(|| CommunityApply {
        title,
        body: text("body", MAX_DESCRIPTION),
    })
}

fn is_wide(raw: &Value) -> bool {
    raw.get("size").and_then(Value::as_str) == Some("wide")
}

/// Cards pair up in order. A wide project ends the current row, and a card left alone gets its
/// own row (drawn wide), so no hole sits beside it and the owner's order holds.
fn pair_up(projects: Vec<(CommunityProject, bool)>) -> Vec<CommunityRow> {
    let mut rows = Vec::new();
    let mut waiting: Option<CommunityProject> = None;
    for (project, wide) in projects {
        if wide {
            rows.extend(waiting.take().map(|p| CommunityRow { projects: vec![p] }));
            rows.push(CommunityRow {
                projects: vec![project],
            });
        } else if let Some(first) = waiting.take() {
            rows.push(CommunityRow {
                projects: vec![first, project],
            });
        } else {
            waiting = Some(project);
        }
    }
    rows.extend(waiting.map(|p| CommunityRow { projects: vec![p] }));
    rows
}

/// `kept` is how many projects are already on the page, for the 100-project limit.
fn read_project(
    raw: &Value,
    now: i64,
    seen: &mut HashSet<String>,
    kept: usize,
) -> Option<CommunityProject> {
    if kept >= MAX_PROJECTS {
        return None;
    }
    let obj = raw.as_object()?;
    let text = |key: &str| obj.get(key).and_then(Value::as_str);

    let id = text("id")?.trim();
    let name = clean(text("name")?, MAX_NAME, false);
    let url = strict_link(text("url")?)?;
    if id.is_empty() || name.is_empty() || seen.contains(id) {
        return None;
    }
    // A project whose end has passed is gone, also when the page was saved before that.
    match obj.get("until") {
        None | Some(Value::Null) => {}
        Some(until) if until.as_i64()? > now => {}
        Some(_) => return None,
    }

    let (kind_label, open_label) = match text("kind") {
        Some("app") => ("App", "Open app"),
        Some("website") => ("Website", "Open website"),
        Some("tool") => ("Tool", "Open"),
        _ => ("Project", "Open"),
    };
    let icon = text("icon").filter(|i| is_icon_name(i)).map(str::to_owned);
    let tint = (text("color") == Some("icon") && icon.is_some())
        .then(|| text("tint").and_then(parse_tint))
        .flatten();
    let host = host_of(&url)?.to_owned();
    let initial = name
        .graphemes(true)
        .next()
        .map(str::to_uppercase)
        .unwrap_or_default();

    let upvotes = obj
        .get("upvotes")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);

    let source_url = text("sourceUrl").and_then(strict_link);
    let open_url = text("openUrl")
        .and_then(strict_link)
        .unwrap_or_else(|| url.clone());
    let source_open_url = source_url.as_ref().map(|su| {
        text("sourceOpenUrl")
            .and_then(strict_link)
            .unwrap_or_else(|| su.clone())
    });

    seen.insert(id.to_owned());
    Some(CommunityProject {
        id: id.to_owned(),
        name,
        maker: clean(text("maker").unwrap_or(""), MAX_NAME, false),
        description: clean(text("description").unwrap_or(""), MAX_DESCRIPTION, true),
        kind_label: kind_label.to_owned(),
        open_label: open_label.to_owned(),
        host,
        source_url,
        source_open_url,
        icon,
        initial,
        // A sum over the bytes, so the same id gets the same look on every run and phone.
        variant: id.bytes().fold(0, |sum, b| sum + i32::from(b)),
        tint,
        upvotes,
        url,
        open_url,
    })
}

/// An `https` link with a plain ASCII host, no user name and no `\`.
fn strict_link(raw: &str) -> Option<String> {
    let url = sanitize_https_url(Some(raw))?;
    let host = host_of(&url)?;
    (url.chars().count() <= MAX_LINK && host.is_ascii() && !url.contains('\\')).then_some(url)
}

/// Names the icon folder can hold; also keeps `../x` out of it.
pub fn is_icon_name(name: &str) -> bool {
    (1..=MAX_ICON).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn parse_tint(raw: &str) -> Option<u32> {
    let hex = raw.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// Drops control characters and direction overrides, collapses repeated spaces and cuts to `max`
/// whole characters ending in "…". With `breaks`, single line breaks stay.
fn clean(raw: &str, max: usize, breaks: bool) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        match c {
            '\n' if breaks => {
                out.truncate(out.trim_end_matches(' ').len());
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            c if c.is_whitespace() => {
                if !out.is_empty() && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            c if c.is_control() || is_direction_mark(c) => {}
            c => out.push(c),
        }
    }
    let out = out.trim_end();
    if out.graphemes(true).count() <= max {
        return out.to_owned();
    }
    let mut cut: String = out.graphemes(true).take(max.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn vector() -> Value {
        serde_json::from_str(include_str!(
            "../../vmate-shared/vectors/community_page.json"
        ))
        .expect("vector parses")
    }

    fn project(id: &str) -> Value {
        json!({
            "id": id, "name": format!("Name {id}"), "maker": "M", "description": "D",
            "kind": "app", "url": format!("https://{id}.example/"), "sourceUrl": null,
            "size": "card", "color": "theme", "icon": null, "tint": null, "until": null
        })
    }

    fn doc(top: Option<Value>, projects: Vec<Value>) -> Value {
        json!({
            "schema": 1, "title": "T", "top": top,
            "sections": [{ "id": "s", "title": "S", "projects": projects }]
        })
    }

    fn ids(page: &CommunityPage) -> Vec<String> {
        page.top
            .iter()
            .chain(
                page.sections
                    .iter()
                    .flat_map(|s| &s.rows)
                    .flat_map(|r| &r.projects),
            )
            .map(|p| p.id.clone())
            .collect()
    }

    fn with(id: &str, key: &str, value: Value) -> Value {
        let mut p = project(id);
        p[key] = value;
        p
    }

    #[test]
    fn the_shared_example_reads() {
        let v = vector();
        let page = read(&v["page"], v["now"].as_i64().unwrap()).unwrap();
        let top = page.top.as_ref().unwrap();
        assert_eq!(top.id, "top00001");
        assert_eq!(top.tint, Some(0x1F7A5C));
        assert_eq!(top.kind_label, "App");
        assert_eq!(top.open_label, "Open app");
        assert_eq!(top.host, "blocks.example");
        assert_eq!(top.open_url, "https://vmate.example/c/top00001");
        assert_eq!(top.source_open_url, None);
        assert_eq!(top.initial, "B");
        assert_eq!(top.upvotes, 12);
        assert_eq!(page.sections[0].title.as_deref(), Some("Study help"));
        assert_eq!(ids(&page), ["top00001", "wide0001", "card0001", "soon0001"]);
        assert_eq!(page.more.len(), 4);
        assert!(page.apply.is_some());
        let notes = &page.sections[0].rows[0].projects[0];
        assert_eq!(
            notes.description,
            "Shared notes for every course.\nUpdated each week."
        );
        assert_eq!(notes.tint, None, "theme colour ignores the tint");
        assert_eq!(notes.upvotes, 3);
        let tracker = &page.sections[1].rows[0].projects[0];
        assert_eq!(tracker.upvotes, 0);
        assert_eq!(
            tracker.source_url.as_deref(),
            Some("https://code.example/results")
        );
        assert_eq!(
            tracker.source_open_url.as_deref(),
            Some("https://vmate.example/c/soon0001/source")
        );
        // Missing or invalid openUrl falls back to the canonical url without losing the project.
        let fallback = read(
            &doc(
                None,
                vec![with("a", "openUrl", json!("http://bad.example"))],
            ),
            NOW,
        )
        .unwrap();
        assert_eq!(
            fallback.sections[0].rows[0].projects[0].open_url,
            "https://a.example/"
        );
        // The stored form holds hidden and ended projects; the server never sends them.
        let ended = json!({ "schema": 1, "sections": [{ "projects": [
            with("a", "until", json!(1_799_999_999)), project("b")] }] });
        assert_eq!(ids(&read(&ended, NOW).unwrap()), ["b"]);
    }

    #[test]
    fn bad_parts_are_dropped_and_the_rest_stays() {
        let mut no_url = project("a");
        no_url.as_object_mut().unwrap().remove("url");
        let cases: Vec<(&str, Value, Vec<&str>)> = vec![
            ("no url", no_url, vec!["ok"]),
            (
                "http",
                with("a", "url", json!("http://a.example/")),
                vec!["ok"],
            ),
            (
                "user name",
                with("a", "url", json!("https://a@b.example/")),
                vec!["ok"],
            ),
            (
                "user name look-alike",
                with("a", "url", json!("https://google.com@evil.example")),
                vec!["ok"],
            ),
            (
                "backslash",
                with("a", "url", json!("https://a.example\\x")),
                vec!["ok"],
            ),
            (
                "non-ascii host",
                with("a", "url", json!("https://bäd.example/")),
                vec!["ok"],
            ),
            (
                "non-ascii path",
                with("a", "url", json!("https://a.example/ä")),
                vec!["a", "ok"],
            ),
            (
                "long link",
                with(
                    "a",
                    "url",
                    json!(format!("https://a.example/{}", "x".repeat(500))),
                ),
                vec!["ok"],
            ),
            ("no name", with("a", "name", json!("  ")), vec!["ok"]),
            ("no id", with("a", "id", json!("")), vec!["ok"]),
            ("not an object", json!("text"), vec!["ok"]),
            ("repeated id", project("ok"), vec!["ok"]),
            (
                "unknown size",
                with("a", "size", json!("huge")),
                vec!["a", "ok"],
            ),
            ("bad until", with("a", "until", json!("soon")), vec!["ok"]),
            (
                "unknown color",
                with("a", "color", json!("neon")),
                vec!["a", "ok"],
            ),
        ];
        for (name, bad, expected) in cases {
            let got = read(&doc(None, vec![bad, project("ok")]), NOW).unwrap();
            assert_eq!(ids(&got), expected, "{name}");
        }

        let kind = read(&doc(None, vec![with("a", "kind", json!("game"))]), NOW).unwrap();
        let p = &kind.sections[0].rows[0].projects[0];
        assert_eq!(
            (p.kind_label.as_str(), p.open_label.as_str()),
            ("Project", "Open")
        );
        for (kind, label, open) in [
            ("website", "Website", "Open website"),
            ("tool", "Tool", "Open"),
        ] {
            let got = read(&doc(None, vec![with("a", "kind", json!(kind))]), NOW).unwrap();
            let p = &got.sections[0].rows[0].projects[0];
            assert_eq!(
                (p.kind_label.as_str(), p.open_label.as_str()),
                (label, open)
            );
        }

        let mut icon_without_tint = with("a", "color", json!("icon"));
        icon_without_tint["icon"] = json!("abc");
        let read_a = |p: Value| {
            read(&doc(None, vec![p]), NOW).unwrap().sections[0].rows[0].projects[0].clone()
        };
        let p = read_a(icon_without_tint.clone());
        assert_eq!((p.tint, p.icon.as_deref()), (None, Some("abc")));
        icon_without_tint["tint"] = json!("#zzzzzz");
        assert_eq!(read_a(icon_without_tint.clone()).tint, None);
        icon_without_tint["tint"] = json!("#0A0B0C");
        assert_eq!(read_a(icon_without_tint).tint, Some(0x0A0B0C));
        assert_eq!(read_a(with("a", "icon", json!("../x"))).icon, None);
        assert_eq!(read_a(with("a", "icon", json!("a/b"))).icon, None);
        assert_eq!(read_a(with("a", "icon", json!("a".repeat(65)))).icon, None);
        assert_eq!(
            read_a(with("a", "sourceUrl", json!("http://x.example"))).source_url,
            None
        );
        assert_eq!(
            read_a(with("a", "name", json!("A\u{202e}b\u{7}  c\n d"))).name,
            "Ab c d"
        );

        // `top` counts for repeated ids: the first one stays.
        let got = read(
            &doc(Some(project("a")), vec![project("a"), project("b")]),
            NOW,
        )
        .unwrap();
        assert_eq!(ids(&got), ["a", "b"]);
        assert_eq!(got.top.unwrap().name, "Name a");

        // A dropped section disappears; a bad section is skipped.
        let raw = json!({ "schema": 1, "sections": [
            { "projects": [json!(null)] }, 5, { "title": "x" }, { "projects": [project("a")] }] });
        assert_eq!(read(&raw, NOW).unwrap().sections.len(), 1);
    }

    #[test]
    fn schema_2_needs_an_update() {
        assert_eq!(
            read(&json!({ "schema": 2, "sections": [] }), NOW),
            Err(GuideError::NeedsUpdate)
        );
        for raw in [
            json!(null),
            json!([]),
            json!({ "schema": 1 }),
            json!({ "sections": [] }),
        ] {
            assert_eq!(read(&raw, NOW), Err(GuideError::Unreachable), "{raw}");
        }
        assert!(
            read(&json!({ "schema": 1, "sections": [] }), NOW)
                .unwrap()
                .sections
                .is_empty()
        );
    }

    #[test]
    fn ended_projects_go_at_the_second() {
        for (delta, stays) in [(-1, false), (0, false), (1, true)] {
            let until = json!(NOW + delta);
            let raw = json!({
                "schema": 1,
                "top": with("t", "until", until.clone()),
                "sections": [{ "projects": [with("s", "until", until), project("z")] }],
            });
            let page = read(&raw, NOW).unwrap();
            let expected: Vec<&str> = if stays {
                vec!["t", "s", "z"]
            } else {
                vec!["z"]
            };
            assert_eq!(ids(&page), expected, "delta {delta}");
            let more: Vec<_> = page.more.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(more, expected, "more, delta {delta}");
            assert_eq!(page.top.is_some(), stays);
        }
    }

    #[test]
    fn cards_pair_up() {
        for (sizes, expected) in [
            ("", vec![]),
            ("c", vec![1]),
            ("cc", vec![2]),
            ("ccc", vec![2, 1]),
            ("cwc", vec![1, 1, 1]),
            ("ccw", vec![2, 1]),
            ("cccc", vec![2, 2]),
            ("w", vec![1]),
            ("wcc", vec![1, 2]),
        ] {
            let projects = sizes
                .chars()
                .enumerate()
                .map(|(i, c)| {
                    with(
                        &format!("p{i}"),
                        "size",
                        json!(if c == 'w' { "wide" } else { "card" }),
                    )
                })
                .collect();
            let page = read(&doc(None, projects), NOW).unwrap();
            let shape: Vec<usize> = page
                .sections
                .iter()
                .flat_map(|s| &s.rows)
                .map(|r| r.projects.len())
                .collect();
            assert_eq!(shape, expected, "{sizes}");
            let order: Vec<_> = ids(&page);
            let want: Vec<_> = (0..sizes.len()).map(|i| format!("p{i}")).collect();
            assert_eq!(order, want, "{sizes} keeps the owner's order");
        }
    }

    #[test]
    fn limits() {
        let many: Vec<Value> = (0..101).map(|i| project(&format!("p{i}"))).collect();
        let sections: Vec<Value> = many.chunks(10).map(|c| json!({ "projects": c })).collect();
        let page_of = |top| {
            read(
                &json!({ "schema": 1, "top": top, "sections": sections }),
                NOW,
            )
            .unwrap()
        };
        let page = page_of(Value::Null);
        assert_eq!(ids(&page).len(), 100);
        assert!(!ids(&page).contains(&"p100".to_owned()));
        let page = page_of(project("t"));
        assert_eq!(ids(&page).len(), 100, "top counts");
        assert_eq!(page.more.len(), 5);
        assert_eq!(page.more[0].id, "t");

        let many_sections: Vec<Value> = (0..25)
            .map(|i| json!({ "projects": [project(&format!("q{i}"))] }))
            .collect();
        let page = read(&json!({ "schema": 1, "sections": many_sections }), NOW).unwrap();
        assert_eq!(page.sections.len(), 20);

        let name = read(&page_with_name(&"n".repeat(61)), NOW)
            .unwrap()
            .sections[0]
            .rows[0]
            .projects[0]
            .name
            .clone();
        assert_eq!(name.chars().count(), 60);
        assert!(name.ends_with('…'));
        let exact = read(&page_with_name(&"n".repeat(60)), NOW)
            .unwrap()
            .sections[0]
            .rows[0]
            .projects[0]
            .name
            .clone();
        assert_eq!(exact, "n".repeat(60));
        let long = with("a", "description", json!("d".repeat(700)));
        let got = read(&doc(None, vec![long]), NOW).unwrap();
        assert_eq!(
            got.sections[0].rows[0].projects[0]
                .description
                .chars()
                .count(),
            600
        );
    }

    fn page_with_name(name: &str) -> Value {
        doc(None, vec![with("a", "name", json!(name))])
    }

    #[test]
    fn initials() {
        for (name, initial) in [
            ("Block Finder", "B"),
            ("éclair", "É"),
            ("👩‍💻 coders", "👩‍💻"),
            ("తెలుగు", "తె"),
        ] {
            let page = read(&page_with_name(name), NOW).unwrap();
            assert_eq!(
                page.sections[0].rows[0].projects[0].initial, initial,
                "{name}"
            );
        }
    }

    #[test]
    fn variant_is_steady() {
        let a = read(&doc(None, vec![project("abc")]), NOW).unwrap();
        let b = read(&doc(None, vec![project("abc")]), NOW).unwrap();
        let v = a.sections[0].rows[0].projects[0].variant;
        assert_eq!(v, b.sections[0].rows[0].projects[0].variant);
        assert_eq!(v, i32::from(b'a') + i32::from(b'b') + i32::from(b'c'));
    }

    #[test]
    fn page_settings() {
        let v = vector();
        let mut raw = v["page"].clone();
        raw["showOnMore"] = json!(false);
        raw["apply"]["open"] = json!(false);
        let page = read(&raw, NOW).unwrap();
        assert!(page.more.is_empty() && page.apply.is_none() && !page.show_on_more);
        let raw = json!({ "schema": 1, "title": " ", "sections": [] });
        let page = read(&raw, NOW).unwrap();
        assert_eq!(page.title, "Community projects");
        assert!(page.show_on_more && page.apply.is_none());
    }

    #[test]
    fn hosts() {
        assert_eq!(host_of("https://a.example/x?y"), Some("a.example"));
        assert_eq!(host_of("https://a.example:8443#z"), Some("a.example:8443"));
        assert_eq!(host_of("https://u@a.example/"), None);
        assert_eq!(host_of("http://a.example/"), None);
        assert_eq!(host_of("https:///x"), None);
    }
}
