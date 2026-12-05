//! Marks: each course's assessments with numbers parsed, its weighted total
//! so far, and when the app first saw each mark posted (VTOP dates none).

use std::collections::{BTreeMap, HashMap, HashSet};

use vtop_proto::types::{MarksData, MarksRecord, MarksRecordEach};

use crate::records::ClassKind;

/// How an assessment, or a course so far, went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ScoreBand {
    /// 75% or more.
    Strong,
    /// 60% to 75%.
    Fair,
    /// Under 60%.
    Low,
    Absent,
    NotPosted,
}

impl ScoreBand {
    pub fn of(percent: Option<f64>) -> Self {
        match percent.filter(|p| p.is_finite()) {
            None => Self::NotPosted,
            Some(p) if p >= 75.0 => Self::Strong,
            Some(p) if p >= 60.0 => Self::Fair,
            Some(_) => Self::Low,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Marks {
    pub semester_id: String,
    /// Unix seconds.
    pub updated_at: i64,
    pub courses: Vec<MarksCourse>,
}

/// One course's marks: theory and lab of an embedded course are two.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct MarksCourse {
    /// `<code>.theory` or `<code>.lab`, as `AttendanceCourse::key`, or `<code>.project` (kind
    /// [`ClassKind::Lab`]).
    pub key: String,
    pub code: String,
    pub name: String,
    pub kind: ClassKind,
    /// True for project components (`EPJ`, `PJT`, `Embedded Project`, `Project`).
    pub is_project: bool,
    /// VTOP's "Embedded Theory", "Lab Only", ...
    pub course_type: String,
    pub faculty: String,
    pub slot: String,
    /// In VTOP's order, numbers first ("Experiment-2" before "Experiment-10").
    pub assessments: Vec<Assessment>,
    /// Weighted marks scored so far, out of [`Self::max_weighted`]; a
    /// re-evaluation counts once, the better of the two.
    pub weighted: f64,
    /// The weightage of what was assessed so far (out of 100).
    pub max_weighted: f64,
    /// `weighted / max_weighted`, 0–100; none before anything is assessed.
    pub percent: Option<f64>,
    pub band: ScoreBand,
    /// The assessment posted last, as far as the app saw: an index into
    /// [`Self::assessments`].
    pub latest: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Assessment {
    pub title: String,
    /// None until posted.
    pub scored: Option<f64>,
    pub max: f64,
    /// The share of the course's 100 it counts for; none when VTOP gives 0.
    pub weightage: Option<f64>,
    /// What it adds to the course's total: VTOP's, else worked out.
    pub weighted: Option<f64>,
    /// VTOP's own weighted mark when it sends one; none when omitted.
    pub reported_weighted: Option<f64>,
    /// `scored / max`, 0–100.
    pub percent: Option<f64>,
    pub band: ScoreBand,
    /// VTOP's status ("Present", "Absent", ...).
    pub status: String,
    /// VTOP's remark; none when blank or it only repeats the score.
    pub remark: Option<String>,
    /// Re-marks an earlier assessment of the same title.
    pub reevaluation: bool,
    /// When the app first saw it posted, Unix seconds.
    pub posted_at: Option<i64>,
}

/// Adds the fetch time for each posted assessment not seen before; whether
/// any was new.
pub fn note_posted(data: &MarksData, seen: &mut HashMap<String, i64>) -> bool {
    let mut added = false;
    for course in Marks::new(data.clone(), seen).courses {
        for assessment in course.assessments {
            if assessment.scored.is_some() || assessment.band == ScoreBand::Absent {
                let id = seen_id(&course.key, &assessment.title);
                seen.entry(id).or_insert_with(|| {
                    added = true;
                    data.update_time as i64
                });
            }
        }
    }
    added
}

fn seen_id(key: &str, title: &str) -> String {
    format!("{key}/{title}")
}

impl Marks {
    pub fn new(data: MarksData, seen: &HashMap<String, i64>) -> Self {
        let mut keys = HashSet::new();
        let courses = data
            .records
            .into_iter()
            .map(|record| {
                let mut course = MarksCourse::new(record, seen);
                // Two rows of one code and kind would share a key.
                if !keys.insert(course.key.clone()) {
                    course.key = format!("{}.{}", course.key, course.slot);
                }
                course
            })
            .collect();
        Self {
            semester_id: data.semester_id,
            updated_at: data.update_time as i64,
            courses,
        }
    }
}

impl MarksCourse {
    pub fn new(record: MarksRecord, seen: &HashMap<String, i64>) -> Self {
        let course_kind = vtop_proto::classify_course_type(&record.coursetype);
        // A project ("Embedded Project", "Project") is lab work, keyed apart from its course's lab.
        let is_project = course_kind == vtop_proto::CourseTypeKind::Project;
        let lab = is_project || course_kind == vtop_proto::CourseTypeKind::Lab;
        let code = record.coursecode.trim().to_string();
        let key = crate::records::course_key(&code, &record.coursetype);
        let assessments: Vec<Assessment> = record
            .marks
            .iter()
            .map(|mark| {
                let mut assessment = Assessment::from(mark);
                assessment.posted_at = seen.get(&seen_id(&key, &assessment.title)).copied();
                assessment
            })
            .collect();
        let (weighted, max_weighted) = totals(&assessments);
        let percent = (max_weighted > 0.0)
            .then_some(weighted / max_weighted * 100.0)
            .filter(|p| p.is_finite());
        // Ties (one fetch saw them all) go to the last in order.
        let latest = assessments
            .iter()
            .enumerate()
            .filter(|(_, a)| a.scored.is_some() || a.band == ScoreBand::Absent)
            .max_by_key(|(_, a)| a.posted_at.unwrap_or(0))
            .map(|(i, _)| i as i32);
        Self {
            key,
            name: record.coursetitle.trim().to_string(),
            code,
            kind: if lab {
                ClassKind::Lab
            } else {
                ClassKind::Theory
            },
            is_project,
            course_type: record.coursetype.trim().to_string(),
            faculty: title_case(&record.faculity),
            slot: record.slot.trim().to_string(),
            weighted: round2(weighted),
            max_weighted: round2(max_weighted),
            percent,
            band: ScoreBand::of(percent),
            latest,
            assessments,
        }
    }
}

impl From<&MarksRecordEach> for Assessment {
    fn from(mark: &MarksRecordEach) -> Self {
        let scored = number(&mark.scoredmark);
        let max = number(&mark.maxmarks).unwrap_or(0.0);
        let weightage = number(&mark.weightage).filter(|w| *w > 0.0);
        let percent = scored
            .filter(|_| max > 0.0)
            .map(|s| s / max * 100.0)
            .filter(|p| p.is_finite());
        let reported_weighted = number(&mark.weightagemark).filter(|_| scored.is_some());
        let weighted = reported_weighted
            .or_else(|| Some(percent? / 100.0 * weightage?))
            .filter(|w| w.is_finite());
        let absent = mark.status.trim().eq_ignore_ascii_case("absent");
        let remark = mark.remark.trim();
        Self {
            title: mark.markstitle.trim().to_string(),
            weighted: weighted.map(round2),
            reported_weighted: reported_weighted.map(round2),
            percent,
            band: if absent {
                ScoreBand::Absent
            } else {
                ScoreBand::of(percent)
            },
            status: mark.status.trim().to_string(),
            remark: (!remark.is_empty() && !number(remark).is_some_and(|r| Some(r) == scored))
                .then(|| remark.to_string()),
            reevaluation: is_reevaluation(&mark.markstitle),
            posted_at: None,
            scored,
            max,
            weightage,
        }
    }
}

/// Weighted scored and assessed so far. A re-evaluation counts as the
/// assessment it re-marks, and only the better of the two is kept.
fn totals(assessments: &[Assessment]) -> (f64, f64) {
    let mut best: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for assessment in assessments {
        let assessed = assessment.scored.is_some() || assessment.band == ScoreBand::Absent;
        let (Some(weightage), true) = (assessment.weightage.filter(|w| w.is_finite()), assessed)
        else {
            continue;
        };
        let title = normalized(&assessment.title);
        let base = normalized(&strip_reevaluation(&assessment.title));
        let key = if assessment.reevaluation && !base.is_empty() {
            base
        } else {
            title
        };
        let entry = best.entry(key).or_insert((0.0, 0.0));
        let gained = assessment.weighted.filter(|w| w.is_finite()).unwrap_or(0.0);
        entry.0 = entry.0.max(gained);
        entry.1 = entry.1.max(weightage);
    }
    best.values()
        .fold((0.0, 0.0), |(gained, possible), (g, p)| {
            (gained + g, possible + p)
        })
}

/// Where "re-evaluation", "re evaluation" or "reevaluation" stands as a
/// word in `lower` (lowercase).
fn reevaluation_at(lower: &str) -> Option<(usize, usize)> {
    let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    lower.match_indices("re").find_map(|(start, _)| {
        let rest = lower.get(start + 2..)?.trim_start_matches([' ', '-']);
        let after = rest.strip_prefix("evaluation")?;
        let end = lower.len() - after.len();
        (boundary(lower.get(..start)?.chars().next_back()) && boundary(after.chars().next()))
            .then_some((start, end))
    })
}

pub fn is_reevaluation(title: &str) -> bool {
    reevaluation_at(&title.to_lowercase()).is_some()
}

/// `title` lowercase, without its "re-evaluation".
pub fn strip_reevaluation(title: &str) -> String {
    let lower = title.to_lowercase();
    reevaluation_at(&lower).map_or_else(
        || lower.clone(),
        |(start, end)| match (lower.get(..start), lower.get(end..)) {
            (Some(head), Some(tail)) => format!("{head}{tail}"),
            _ => lower.clone(),
        },
    )
}

pub fn normalized(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// VTOP's cell as a number: "10.65", "15 %"; none when empty or not one.
fn number(raw: &str) -> Option<f64> {
    raw.replace('%', "")
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
}

fn round2(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let scaled = value * 100.0;
    if !scaled.is_finite() {
        return value;
    }
    scaled.round() / 100.0
}

/// "SHAIK WASIM AKRAM" → "Shaik Wasim Akram"; mixed case is kept (as
/// `records::person_name`, whose names carry a school suffix).
fn title_case(raw: &str) -> String {
    let name = raw.trim();
    if name != name.to_uppercase() {
        return name.to_string();
    }
    name.split_whitespace()
        .map(|word| match word.chars().next() {
            Some(first) if word.chars().count() > 1 && !word.contains('.') => {
                format!(
                    "{first}{}",
                    word.get(first.len_utf8()..)
                        .unwrap_or_default()
                        .to_lowercase()
                )
            }
            _ => word.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests;
