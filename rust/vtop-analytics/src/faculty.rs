//! Pure VIT-AP faculty directory view models, detail formatting, and deterministic
//! timetable-to-faculty name matching. Zero I/O.

use std::collections::{BTreeSet, HashMap};

use vtop_proto::types::{FacultyDetailData, FacultyDirectoryData, FacultyDirectoryEntry};

use crate::profile::{Field, has_value, nice_case, nice_label};

/// Honorific tokens ignored when deriving initials or matching faculty names.
const HONORIFICS: [&str; 8] = ["dr", "prof", "professor", "mr", "mrs", "ms", "shri", "smt"];

/// One faculty member in the searchable directory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyMember {
    pub emp_id: String,
    pub name: String,
    /// Up to two uppercase letters, skipping honorifics like "Dr.".
    pub initials: String,
    pub designation: String,
    pub school: String,
    /// Populated when this faculty member's detail page is cached locally.
    pub cabin: Option<String>,
    /// Populated when this faculty member's detail page is cached locally.
    pub email: Option<String>,
}

/// The searchable faculty directory, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyDirectory {
    pub entries: Vec<FacultyMember>,
    /// Distinct non-empty school/centre names in alphabetical order.
    pub schools: Vec<String>,
    /// Unix seconds.
    pub updated_at: i64,
}

/// One open-hours row on a faculty member's detail sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyOpenHour {
    pub day: String,
    pub timings: String,
}

/// Detailed view of a single faculty member.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyDetail {
    pub emp_id: String,
    pub name: String,
    pub initials: String,
    pub designation: String,
    pub department: String,
    pub school: String,
    pub cabin: Option<String>,
    pub email: Option<String>,
    pub intercom: Option<String>,
    pub mobile: Option<String>,
    pub research: Option<String>,
    /// Inline VTOP photo as base64 without the `data:` prefix; empty when absent.
    pub photo: String,
    pub open_hours: Vec<FacultyOpenHour>,
    pub more: Vec<Field>,
    /// Unix seconds.
    pub updated_at: i64,
}

/// Result of resolving a timetable/course faculty string against cached directory & detail data.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FacultyLookup {
    pub emp_id: String,
    pub name: String,
    pub initials: String,
    pub designation: String,
    pub school: String,
    pub cabin: Option<String>,
    pub email: Option<String>,
    /// Full detail when already cached on disk.
    pub detail: Option<FacultyDetail>,
}

impl FacultyDirectory {
    /// Builds the view directory, enriching entries with any already-cached detail
    /// records keyed by `emp_id` so cabin and email appear and become searchable.
    pub fn build(
        data: FacultyDirectoryData,
        cached_details: &HashMap<String, FacultyDetailData>,
    ) -> Self {
        let mut schools = BTreeSet::new();
        let mut entries: Vec<FacultyMember> = data
            .entries
            .into_iter()
            .map(|entry| {
                let detail = cached_details.get(&entry.emp_id);
                let name = nice_case(&entry.name);
                let school = clean_opt(&entry.school)
                    .or_else(|| detail.and_then(|d| clean_opt(&d.school)))
                    .unwrap_or_default();
                if !school.is_empty() {
                    schools.insert(school.clone());
                }
                let designation = clean_opt(&entry.designation)
                    .or_else(|| detail.and_then(|d| clean_opt(&d.designation)))
                    .map(|s| nice_case(&s))
                    .unwrap_or_default();
                let cabin = detail.and_then(|d| clean_opt(&d.cabin));
                let email = detail.and_then(|d| clean_opt(&d.email));
                FacultyMember {
                    emp_id: entry.emp_id,
                    initials: faculty_initials(&name),
                    name,
                    designation,
                    school,
                    cabin,
                    email,
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.emp_id.cmp(&b.emp_id))
        });
        Self {
            entries,
            schools: schools.into_iter().collect(),
            updated_at: data.update_time as i64,
        }
    }
}

impl FacultyDetail {
    /// Formats raw VTOP detail data, falling back to directory summary fields when VTOP
    /// omits name/designation/school on the detail table.
    pub fn from_data(data: FacultyDetailData, summary: Option<&FacultyDirectoryEntry>) -> Self {
        let raw_name = clean_opt(&data.name)
            .or_else(|| summary.and_then(|s| clean_opt(&s.name)))
            .unwrap_or_default();
        let name = nice_case(&raw_name);
        let designation = clean_opt(&data.designation)
            .or_else(|| summary.and_then(|s| clean_opt(&s.designation)))
            .map(|s| nice_case(&s))
            .unwrap_or_default();
        let department = clean_opt(&data.department)
            .map(|s| nice_case(&s))
            .unwrap_or_default();
        let school = clean_opt(&data.school)
            .or_else(|| summary.and_then(|s| clean_opt(&s.school)))
            .unwrap_or_default();
        let open_hours = data
            .open_hours
            .into_iter()
            .filter(|h| has_value(&h.day) && has_value(&h.timings))
            .map(|h| FacultyOpenHour {
                day: format_day(&h.day),
                timings: h.timings.trim().to_owned(),
            })
            .collect();
        let more = data
            .extra
            .into_iter()
            .filter(|f| has_value(&f.value))
            .map(|f| Field {
                label: nice_label(&f.label),
                value: nice_case(&f.value),
                raw: f.value.trim().to_owned(),
                secret: false,
            })
            .collect();

        Self {
            emp_id: data.emp_id,
            initials: faculty_initials(&name),
            name,
            designation,
            department,
            school,
            cabin: clean_opt(&data.cabin),
            email: clean_opt(&data.email),
            intercom: clean_opt(&data.intercom),
            mobile: clean_opt(&data.mobile),
            research: clean_opt(&data.research),
            photo: data.photo,
            open_hours,
            more,
            updated_at: data.update_time as i64,
        }
    }
}

/// Resolves a timetable or attendance faculty label (e.g. `"KANKANALA SRINIVAS - SENSE"`,
/// `"70123 - Dr. Asha Rao - SCOPE"`, or `"Asha Rao"`) to the best matching directory entry.
pub fn match_faculty_entry<'a>(
    query: &str,
    entries: &'a [FacultyDirectoryEntry],
) -> Option<&'a FacultyDirectoryEntry> {
    let parsed = parse_query(query);
    if let Some(ref wanted_id) = parsed.emp_id
        && let Some(exact) = entries.iter().find(|e| e.emp_id == *wanted_id)
    {
        return Some(exact);
    }
    if parsed.words.is_empty() {
        return None;
    }

    let mut src_sorted = parsed.words.clone();
    src_sorted.sort_unstable();
    let src_joined = src_sorted.concat();

    // Lower score is better: (tier, distance, school_mismatch)
    let mut best: Option<((u8, usize, u8), &'a FacultyDirectoryEntry)> = None;

    for entry in entries {
        let tgt_words = clean_words(&entry.name);
        if tgt_words.is_empty() {
            continue;
        }
        let school_mismatch = match parsed.school.as_deref() {
            Some(hint) if !entry.school.is_empty() => {
                u8::from(!entry.school.eq_ignore_ascii_case(hint))
            }
            _ => 0,
        };

        let mut tgt_sorted = tgt_words.clone();
        tgt_sorted.sort_unstable();
        let tgt_joined = tgt_sorted.concat();

        let candidate_score = if src_joined == tgt_joined {
            Some((0, 0, school_mismatch))
        } else if words_subset_match(&parsed.words, &tgt_words) {
            Some((
                1,
                parsed.words.len().abs_diff(tgt_words.len()),
                school_mismatch,
            ))
        } else if initial_expanded_match(&parsed.words, &tgt_words) {
            Some((
                2,
                parsed.words.len().abs_diff(tgt_words.len()),
                school_mismatch,
            ))
        } else {
            let max_dist = if src_joined.len() > 10 { 2 } else { 1 };
            let dist = levenshtein(&src_joined, &tgt_joined);
            (dist <= max_dist && src_joined.len() >= 4).then_some((3, dist, school_mismatch))
        };

        if let Some(score) = candidate_score
            && best.is_none_or(|(best_score, _)| score < best_score)
        {
            best = Some((score, entry));
        }
    }

    best.map(|(_, entry)| entry)
}

/// Builds a [`FacultyLookup`] for a faculty string given the cached directory and an
/// optional already-cached detail record for the matched `emp_id`.
pub fn build_lookup(
    entry: &FacultyDirectoryEntry,
    detail: Option<FacultyDetailData>,
) -> FacultyLookup {
    let view_detail = detail.map(|d| FacultyDetail::from_data(d, Some(entry)));
    let name = view_detail
        .as_ref()
        .map(|d| d.name.clone())
        .unwrap_or_else(|| nice_case(&entry.name));
    let designation = view_detail
        .as_ref()
        .map(|d| d.designation.clone())
        .unwrap_or_else(|| {
            clean_opt(&entry.designation)
                .map(|s| nice_case(&s))
                .unwrap_or_default()
        });
    let school = view_detail
        .as_ref()
        .map(|d| d.school.clone())
        .unwrap_or_else(|| entry.school.trim().to_owned());
    let cabin = view_detail.as_ref().and_then(|d| d.cabin.clone());
    let email = view_detail.as_ref().and_then(|d| d.email.clone());
    FacultyLookup {
        emp_id: entry.emp_id.clone(),
        initials: faculty_initials(&name),
        name,
        designation,
        school,
        cabin,
        email,
        detail: view_detail,
    }
}

struct ParsedQuery {
    emp_id: Option<String>,
    school: Option<String>,
    words: Vec<String>,
}

fn parse_query(raw: &str) -> ParsedQuery {
    let parts: Vec<&str> = raw
        .split(" - ")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let mut emp_id = None;
    let mut school = None;
    let mut name_parts: Vec<&str> = Vec::new();

    for (index, part) in parts.iter().enumerate() {
        if index == 0 && part.len() >= 4 && part.chars().all(|c| c.is_ascii_digit()) {
            emp_id = Some((*part).to_owned());
        } else if index + 1 == parts.len()
            && parts.len() >= 2
            && part.len() <= 12
            && part.chars().all(|c| c.is_ascii_uppercase() || c == '&')
        {
            school = Some((*part).to_owned());
        } else {
            name_parts.push(part);
        }
    }

    let name_text = if name_parts.is_empty() {
        raw.to_owned()
    } else {
        name_parts.join(" ")
    };

    ParsedQuery {
        emp_id,
        school,
        words: clean_words(&name_text),
    }
}

fn clean_words(input: &str) -> Vec<String> {
    let mut cleaned = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii_alphabetic() {
            cleaned.push(ch.to_ascii_lowercase());
        } else {
            cleaned.push(' ');
        }
    }
    cleaned
        .split_whitespace()
        .filter(|w| !HONORIFICS.contains(w))
        .map(str::to_owned)
        .collect()
}

fn words_subset_match(a: &[String], b: &[String]) -> bool {
    let common_count = a.iter().filter(|w| b.contains(w)).count();
    let has_significant = a.iter().filter(|w| b.contains(w)).any(|w| w.len() >= 4);
    has_significant && (common_count == a.len() || common_count == b.len())
}

/// Matches names where one side abbreviates a word to its single-letter initial
/// (e.g. `"k srinivas"` vs `"kankanala srinivas"` or `"asha r"` vs `"asha rao"`).
fn initial_expanded_match(a: &[String], b: &[String]) -> bool {
    if a.len() < 2 || b.len() < 2 {
        return false;
    }
    let (shorter, longer) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut has_full_match = false;
    let mut used = vec![false; longer.len()];

    for w in shorter {
        let matched = longer.iter().enumerate().position(|(idx, candidate)| {
            if used.get(idx).copied().unwrap_or(true) {
                return false;
            }
            if candidate == w {
                if w.len() >= 4 {
                    has_full_match = true;
                }
                return true;
            }
            (w.len() == 1 && candidate.starts_with(w.as_str()))
                || (candidate.len() == 1 && w.starts_with(candidate.as_str()))
        });
        let Some(idx) = matched else {
            return false;
        };
        if let Some(slot) = used.get_mut(idx) {
            *slot = true;
        }
    }
    has_full_match
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b_bytes = b.as_bytes();
    let a_bytes = a.as_bytes();
    let mut prev: Vec<usize> = (0..=a_bytes.len()).collect();
    let mut curr = vec![0; a_bytes.len() + 1];

    for (i, &bc) in b_bytes.iter().enumerate() {
        if let Some(first) = curr.first_mut() {
            *first = i + 1;
        }
        for (j, &ac) in a_bytes.iter().enumerate() {
            let cost = usize::from(ac != bc);
            let sub = prev.get(j).copied().unwrap_or(0) + cost;
            let ins = prev.get(j + 1).copied().unwrap_or(0) + 1;
            let del = curr.get(j).copied().unwrap_or(0) + 1;
            if let Some(slot) = curr.get_mut(j + 1) {
                *slot = sub.min(ins).min(del);
            }
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev.last().copied().unwrap_or(0)
}

fn faculty_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|part| {
            let stripped: String = part
                .chars()
                .filter(char::is_ascii_alphabetic)
                .map(|c| c.to_ascii_lowercase())
                .collect();
            !stripped.is_empty() && !HONORIFICS.contains(&stripped.as_str())
        })
        .collect();
    let picked = if words.is_empty() {
        name.split_whitespace().collect::<Vec<_>>()
    } else {
        words
    };
    picked
        .into_iter()
        .take(2)
        .filter_map(|p| p.chars().find(|c| c.is_alphabetic()))
        .flat_map(char::to_uppercase)
        .collect()
}

fn clean_opt(value: &str) -> Option<String> {
    let trimmed = value.trim();
    has_value(trimmed).then(|| trimmed.to_owned())
}

fn format_day(day: &str) -> String {
    match day.trim().to_ascii_uppercase().as_str() {
        "MON" | "MONDAY" => "Monday".into(),
        "TUE" | "TUES" | "TUESDAY" => "Tuesday".into(),
        "WED" | "WEDNESDAY" => "Wednesday".into(),
        "THU" | "THUR" | "THURS" | "THURSDAY" => "Thursday".into(),
        "FRI" | "FRIDAY" => "Friday".into(),
        "SAT" | "SATURDAY" => "Saturday".into(),
        "SUN" | "SUNDAY" => "Sunday".into(),
        _ => nice_case(day),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vtop_proto::types::FacultyOpenHour as RawOpenHour;

    fn sample_entries() -> Vec<FacultyDirectoryEntry> {
        vec![
            FacultyDirectoryEntry {
                emp_id: "70123".into(),
                name: "Dr. Asha Rao".into(),
                designation: "Associate Professor".into(),
                school: "SCOPE".into(),
            },
            FacultyDirectoryEntry {
                emp_id: "70456".into(),
                name: "KANKANALA SRINIVAS".into(),
                designation: "PROFESSOR".into(),
                school: "SENSE".into(),
            },
            FacultyDirectoryEntry {
                emp_id: "70789".into(),
                name: "Dr. Bileesh P Babu".into(),
                designation: "Assistant Professor".into(),
                school: "SCOPE".into(),
            },
        ]
    }

    #[test]
    fn initials_skip_honorifics() {
        assert_eq!(faculty_initials("Dr. Asha Rao"), "AR");
        assert_eq!(faculty_initials("Prof. Kankanala Srinivas"), "KS");
        assert_eq!(faculty_initials("Bileesh P Babu"), "BP");
    }

    #[test]
    fn directory_sorts_collects_schools_and_merges_cached_details() {
        let dir = FacultyDirectoryData {
            entries: sample_entries(),
            update_time: 100,
        };
        let mut cached = HashMap::new();
        cached.insert(
            "70123".into(),
            FacultyDetailData {
                emp_id: "70123".into(),
                name: "Dr. Asha Rao".into(),
                designation: "Associate Professor".into(),
                department: "CSE".into(),
                school: "SCOPE".into(),
                email: "asha.rao@vitap.ac.in".into(),
                cabin: "CB-214".into(),
                intercom: "-".into(),
                mobile: "NA".into(),
                research: "Distributed Systems".into(),
                photo: String::new(),
                open_hours: vec![RawOpenHour {
                    day: "MON".into(),
                    timings: "02:00 PM - 04:00 PM".into(),
                }],
                extra: Vec::new(),
                update_time: 120,
            },
        );
        let built = FacultyDirectory::build(dir, &cached);
        assert_eq!(built.schools, vec!["SCOPE", "SENSE"]);
        let asha = built
            .entries
            .iter()
            .find(|e| e.emp_id == "70123")
            .expect("asha");
        assert_eq!(asha.cabin.as_deref(), Some("CB-214"));
        assert_eq!(asha.email.as_deref(), Some("asha.rao@vitap.ac.in"));
        assert_eq!(asha.initials, "AR");

        let detail = FacultyDetail::from_data(cached.remove("70123").unwrap(), None);
        assert_eq!(detail.intercom, None);
        assert_eq!(detail.mobile, None);
        assert_eq!(detail.open_hours[0].day, "Monday");
    }

    #[test]
    fn matches_exact_id_reordered_names_school_suffix_and_initials() {
        let entries = sample_entries();
        assert_eq!(
            match_faculty_entry("70123 - SOME VARIATION - SCOPE", &entries)
                .map(|e| e.emp_id.as_str()),
            Some("70123")
        );
        assert_eq!(
            match_faculty_entry("KANKANALA SRINIVAS - SENSE", &entries).map(|e| e.emp_id.as_str()),
            Some("70456")
        );
        assert_eq!(
            match_faculty_entry("Rao Asha", &entries).map(|e| e.emp_id.as_str()),
            Some("70123")
        );
        assert_eq!(
            match_faculty_entry("K Srinivas - SENSE", &entries).map(|e| e.emp_id.as_str()),
            Some("70456")
        );
        assert_eq!(
            match_faculty_entry("Bileesh Babu - SCOPE", &entries).map(|e| e.emp_id.as_str()),
            Some("70789")
        );
        assert_eq!(match_faculty_entry("Unknown Person", &entries), None);
    }
}
