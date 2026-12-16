//! VITian's answers as the pages VTOP's parsers give, written the same way so that switching
//! between the two reports no change that did not happen.
//!
//! VITian's lists disagree on which semester is current and can mix two, so every mapper keeps
//! only the requested semester's rows and gives none without any: an empty page would overwrite a
//! good one. What VITian leaves out is kept from `existing`, the page as saved, when it is the same
//! semester's.

use vtop_proto::dates::Weekday;
use vtop_proto::parser::marks::in_fixed_order;
use vtop_proto::types::{
    AttendanceData, AttendanceRecord, ClassKind, ExamScheduleData, ExamScheduleRecord,
    FullAttendanceData, FullAttendanceRecord, MarksData, MarksRecord, MarksRecordEach, MentorData,
    MentorMessage, PerExamScheduleRecord, ProfileField, SemesterData, SemesterInfo,
    TimetableCourse, TimetableData, TimetableSlot,
};
use vtop_proto::{CourseTypeKind, classify_course_type};

use crate::wire::{
    AllDayTimetableResponse, AttendanceCalculatorResponse, AttendanceViewResponse, ExamPaperRow,
    ExamScheduleResponse, MarksResponse, ProctorDetailResponse, ProctorMessageResponse,
    RegisteredCourse, RegisteredCoursesResponse, SemesterListResponse, VitianAttendanceMeta,
};

/// Minutes by which VITian's and VTOP's times for one class may differ (VTOP starts some at
/// 11:01); a class that really moves goes further.
const SAME_CLASS: i32 = 10;
/// A lab period, in minutes.
const PERIOD: i32 = 50;

/// VTOP's long name for a course type: "ETH" is "Embedded Theory".
fn full_type(course_type: &str) -> &str {
    match course_type {
        "ETH" => "Embedded Theory",
        "ELA" => "Embedded Lab",
        "EPJ" => "Embedded Project",
        "TH" => "Theory Only",
        "LO" => "Lab Only",
        "SS" => "Soft Skill",
        other => other,
    }
}

/// "04:00 PM" or "16:00" as minutes since midnight.
fn minutes(raw: &str) -> Option<i32> {
    let upper = raw.trim().to_ascii_uppercase();
    let (clock, shift) = if let Some(clock) = upper.strip_suffix("PM") {
        (clock, Some(12))
    } else if let Some(clock) = upper.strip_suffix("AM") {
        (clock, Some(0))
    } else {
        (upper.as_str(), None)
    };
    let (hour, minute) = clock.trim().split_once(':')?;
    let (hour, minute): (i32, i32) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match shift {
        Some(shift) if (1..=12).contains(&hour) => hour % 12 + shift,
        Some(_) => return None,
        None => hour,
    };
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some(hour * 60 + minute)
}

fn hh_mm(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// "88.0" as "88"; text that is no number as it is.
fn short_number(raw: &str) -> String {
    raw.parse::<f64>()
        .map_or_else(|_| raw.to_string(), |n| n.to_string())
}

/// [`short_number`], a missing count as 0.
fn count(raw: &str) -> String {
    if raw.is_empty() {
        "0".into()
    } else {
        short_number(raw)
    }
}

fn or_dash(raw: &str) -> String {
    if raw.is_empty() { "-" } else { raw }.to_string()
}

/// Two spellings of one person: titles, dots, case and word order aside.
fn same_person(a: &str, b: &str) -> bool {
    let words = |name: &str| {
        let mut words: Vec<String> = name
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|w| !matches!(w.as_str(), "" | "dr" | "prof" | "mr" | "mrs" | "ms"))
            .collect();
        words.sort();
        words
    };
    words(a) == words(b)
}

/// The faculty as VTOP writes them, "Name - SCHOOL". VITian has the name only: the same person
/// stays as saved, and another takes over the school, since a course rarely leaves it.
fn faculty(name: &str, saved: &str) -> String {
    let (saved_name, school) = saved.rsplit_once(" - ").unwrap_or((saved, ""));
    if name.is_empty() || same_person(name, saved) || same_person(name, saved_name) {
        saved.to_string()
    } else if school.is_empty() || name.contains(" - ") {
        name.to_string()
    } else {
        format!("{name} - {school}")
    }
}

/// "CB - 423" or "AB-2 - 114" as its block and room; a room without a block has "".
fn block_and_room(raw: &str) -> (&str, &str) {
    raw.rsplit_once(" - ")
        .or_else(|| raw.rsplit_once('-'))
        .map_or(("", raw.trim()), |(block, room)| {
            (block.trim(), room.trim())
        })
}

/// Puts `items` in the order they were saved in, new ones last.
fn in_saved_order<T, S>(items: &mut [T], saved: &[S], same: impl Fn(&T, &S) -> bool) {
    items.sort_by_cached_key(|item| {
        saved
            .iter()
            .position(|s| same(item, s))
            .unwrap_or(usize::MAX)
    });
}

/// The requested semester's registered courses.
fn registered_in<'a>(
    registered: &'a RegisteredCoursesResponse,
    semester: &str,
) -> Vec<&'a RegisteredCourse> {
    registered
        .course_page
        .iter()
        .filter(|c| &*c.semester_sub_id == semester)
        .collect()
}

pub fn map_semesters(resp: &SemesterListResponse, now_unix: u64) -> Option<SemesterData> {
    let semesters: Vec<SemesterInfo> = resp
        .semester_list
        .iter()
        .filter(|s| !s.semester_sub_id.is_empty())
        .map(|s| SemesterInfo {
            id: s.semester_sub_id.to_string(),
            // As VTOP's parser does.
            name: s.semester_description.replace("- AMR", ""),
        })
        .collect();
    (!semesters.is_empty()).then_some(SemesterData {
        semesters,
        update_time: now_unix,
    })
}

/// The attendance summary, and for each course what its class-by-class page is asked for with.
pub fn map_attendance(
    resp: &AttendanceViewResponse,
    registered_courses: &RegisteredCoursesResponse,
    requested_semester: &str,
    existing: Option<&AttendanceData>,
    now_unix: u64,
) -> Option<(AttendanceData, Vec<VitianAttendanceMeta>)> {
    if requested_semester.is_empty() {
        return None;
    }
    let saved = existing
        .filter(|e| e.semester_id == requested_semester)
        .map_or(&[][..], |e| &e.records);
    let registered = registered_in(registered_courses, requested_semester);
    let (mut records, mut metas) = (Vec::new(), Vec::new());
    for row in &resp.view_attendance_cal {
        if &*row.semester_sub_id != requested_semester {
            continue;
        }
        let was = saved
            .iter()
            .find(|r| r.course_id == *row.course_id && r.course_type == *row.course_type);
        let course = registered.iter().find(|c| c.class_id == row.class_id);
        let room = course.map_or("", |c| block_and_room(&c.room_number).1);
        // "AP2026272000055 - B2+TB2 - 315".
        let course_code = match was {
            Some(was) if room.is_empty() && was.course_code.starts_with(&*row.class_id) => {
                was.course_code.clone()
            }
            _ => format!("{} - {} - {}", row.class_id, row.slot_name, or_dash(room)),
        };
        let percent = short_number(&row.attendance_percentage);
        records.push(AttendanceRecord {
            serial: String::new(),
            category: was.map_or_default(|r| r.category.clone()),
            course_name: format!(
                "{} - {} - {}",
                row.course_code,
                row.course_title,
                full_type(&row.course_type)
            ),
            course_code,
            course_type: row.course_type.to_string(),
            faculty_detail: faculty(
                course.map_or("", |c| &c.emp_name),
                was.map_or("", |r| &r.faculty_detail),
            ),
            classes_attended: count(&row.total_student_units),
            total_classes: count(&row.total_units),
            attendance_percentage: if percent.is_empty() {
                percent
            } else {
                format!("{percent}%")
            },
            attendence_fat_cat: was.map_or_else(|| "-".into(), |r| r.attendence_fat_cat.clone()),
            debar_status: was.map_or_else(|| "-".into(), |r| r.debar_status.clone()),
            course_id: row.course_id.to_string(),
        });
        metas.push(VitianAttendanceMeta {
            course_id: row.course_id.to_string(),
            course_type: row.course_type.to_string(),
            semester_sub_id: row.semester_sub_id.to_string(),
            class_id: row.class_id.to_string(),
            attendance_slot: row.attendance_slot.to_string(),
            pattern_id: row.pattern_id,
            class_group_id: row.class_group_id.to_string(),
        });
    }
    if records.is_empty() {
        return None;
    }
    in_saved_order(&mut records, saved, |r, s| {
        r.course_id == s.course_id && r.course_type == s.course_type
    });
    for (n, record) in (1..).zip(&mut records) {
        record.serial = format!("{n}");
    }
    let data = AttendanceData {
        records,
        semester_id: requested_semester.to_string(),
        update_time: now_unix,
    };
    Some((data, metas))
}

/// One course's classes. The rows name no semester: the request's [`VitianAttendanceMeta`] does,
/// so it must be `requested_semester`'s. VITian has no remarks: a class keeps its saved one while
/// its status stays the same.
pub fn map_full_attendance(
    resp: &AttendanceCalculatorResponse,
    requested_semester: &str,
    course_id: &str,
    course_type: &str,
    existing: Option<&FullAttendanceData>,
    now_unix: u64,
) -> Option<FullAttendanceData> {
    if requested_semester.is_empty() || resp.attendance_detail.is_empty() {
        return None;
    }
    let saved = existing
        .filter(|e| {
            e.semester_id == requested_semester
                && e.course_id == course_id
                && e.course_type == course_type
        })
        .map_or(&[][..], |e| &e.records);
    let records = (1..)
        .zip(&resp.attendance_detail)
        .map(|(n, row)| {
            let day = Weekday::parse_word_ascii_ci(&row.attendance_day)
                .map_or(&*row.attendance_day, |day| day.short())
                .to_uppercase();
            let time = row
                .class_time
                .split_once('-')
                .and_then(|(start, end)| Some((minutes(start)?, minutes(end)?)))
                .map_or_else(
                    || row.class_time.to_string(),
                    |(start, end)| format!("{}-{}", hh_mm(start), hh_mm(end)),
                );
            let day_time = format!("{day} / {time}");
            let status = class_status(&row.attendance_status_description, &row.attendance_status);
            let was = saved.iter().find(|s| {
                s.date == *row.attendance_date
                    && s.slot == *row.attendance_slot
                    && s.day_time == day_time
                    && s.status == status
            });
            FullAttendanceRecord {
                serial: format!("{n}"),
                date: row.attendance_date.to_string(),
                slot: row.attendance_slot.to_string(),
                day_time,
                status,
                remark: was.map_or_default(|s| s.remark.clone()),
            }
        })
        .collect();
    Some(FullAttendanceData {
        records,
        semester_id: requested_semester.to_string(),
        update_time: now_unix,
        course_id: course_id.to_string(),
        course_type: course_type.to_string(),
    })
}

/// A class's status in VTOP's words.
fn class_status(description: &str, code: &str) -> String {
    let said = if description.is_empty() {
        code
    } else {
        description
    };
    match said.replace(' ', "").to_lowercase().as_str() {
        "p" | "present" => "Present",
        "a" | "absent" => "Absent",
        "o" | "od" | "onduty" => "On Duty",
        _ => said,
    }
    .to_string()
}

/// The weekly timetable. None when a class cannot be placed (no course code, day or time): left
/// out, it would read as removed.
pub fn map_timetable(
    resp: &AllDayTimetableResponse,
    registered_courses: &RegisteredCoursesResponse,
    requested_semester: &str,
    existing: Option<&TimetableData>,
    now_unix: u64,
) -> Option<TimetableData> {
    if requested_semester.is_empty() {
        return None;
    }
    let existing = existing.filter(|e| e.semester_id == requested_semester);
    let saved = existing.map_or(&[][..], |e| &e.slots);
    let registered = registered_in(registered_courses, requested_semester);
    let courses = timetable_courses(&registered, existing.map_or(&[], |e| &e.courses));

    // (weekday, start) beside each slot, to sort by.
    let mut slots: Vec<(u8, i32, TimetableSlot)> = Vec::new();
    for (weekday, rows) in &resp.time_table.0 {
        for row in rows {
            if &*row.semester_sub_id != requested_semester {
                continue;
            }
            let weekday = Weekday::parse_word_ascii_ci(weekday.trim())?;
            let start = minutes(&row.class_start_time)?;
            let end = minutes(&row.class_end_time).filter(|&end| end > start)?;
            let course = registered.iter().find(|c| c.class_id == row.class_id);
            let code = [Some(&row.course_code), course.map(|c| &c.course_code)]
                .into_iter()
                .flatten()
                .find(|code| !code.is_empty())?;
            let kind = match classify_course_type(&row.course_type) {
                CourseTypeKind::Lab => ClassKind::Lab,
                CourseTypeKind::Theory | CourseTypeKind::Project => ClassKind::Theory,
            };

            let of_course: Vec<&TimetableSlot> = saved
                .iter()
                .filter(|s| s.course_code == **code && s.kind == kind)
                .collect();
            let periods = saved_periods(&of_course, weekday, start, end)
                .unwrap_or_else(|| split_periods(&row.slot_name, kind, start, end));
            // Another class of the course stands in for a new one.
            let like = periods
                .first()
                .and_then(|p| p.saved)
                .or(of_course.first().copied());

            let room_number = [Some(&row.room_number), course.map(|c| &c.room_number)]
                .into_iter()
                .flatten()
                .find(|room| !room.is_empty())
                .map_or("", |room| room);
            let (block, room) = block_and_room(room_number);
            let course_type = full_type(&row.course_type);
            for period in periods {
                let was = period.saved.or(like);
                slots.push((
                    weekday.mon0(),
                    period.start,
                    TimetableSlot {
                        serial: period.saved.map_or_default(|s| s.serial.clone()),
                        day: weekday.short().to_uppercase(),
                        slot: period.label,
                        course_code: code.to_string(),
                        course_type: row.course_type.to_string(),
                        room_no: if room.is_empty() {
                            was.map_or_default(|s| s.room_no.clone())
                        } else {
                            room.to_string()
                        },
                        block: vtop_block(block, was.or(saved.first())),
                        start_time: hh_mm(period.start),
                        end_time: hh_mm(period.end),
                        name: row.course_title.to_string(),
                        kind,
                        faculty: faculty(
                            course.map_or("", |c| &c.emp_name),
                            was.map_or("", |s| &s.faculty),
                        ),
                        credits: courses
                            .iter()
                            .find(|c| {
                                c.course_code == **code
                                    && c.course_type == course_type
                                    && !c.credits.is_empty()
                            })
                            .map(|c| c.credits.clone())
                            .unwrap_or_else(|| was.map_or_default(|s| s.credits.clone())),
                    },
                ));
            }
        }
    }
    if slots.is_empty() {
        return None;
    }
    // VTOP lists a day's theory, then its labs.
    slots.sort_by_key(|(day, start, slot)| (*day, slot.kind == ClassKind::Lab, *start));
    Some(TimetableData {
        slots: (1..)
            .zip(slots)
            .map(|(n, (_, _, mut slot))| {
                if slot.serial.is_empty() {
                    slot.serial = format!("{n}");
                }
                slot
            })
            .collect(),
        courses,
        semester_id: requested_semester.to_string(),
        update_time: now_unix,
    })
}

/// Every registered course, those without a class in the week too; as saved when VITian lists none.
fn timetable_courses(
    registered: &[&RegisteredCourse],
    saved: &[TimetableCourse],
) -> Vec<TimetableCourse> {
    if registered.is_empty() {
        return saved.to_vec();
    }
    let same = |a: &TimetableCourse, b: &TimetableCourse| {
        a.course_code == b.course_code && a.course_type == b.course_type
    };
    let mut courses: Vec<TimetableCourse> = Vec::new();
    for c in registered {
        let mut course = TimetableCourse {
            course_code: c.course_code.to_string(),
            name: c.course_title.to_string(),
            course_type: full_type(&c.course_type).to_string(),
            credits: String::new(),
        };
        if courses.iter().any(|known| same(known, &course)) {
            continue;
        }
        if let Some(was) = saved.iter().find(|s| same(s, &course)) {
            course.credits.clone_from(&was.credits);
        }
        courses.push(course);
    }
    in_saved_order(&mut courses, saved, same);
    courses
}

/// One slot's time and label, and the saved slot they are from.
struct Period<'a> {
    start: i32,
    end: i32,
    label: String,
    saved: Option<&'a TimetableSlot>,
}

/// The saved slots of a course that make up its class from `start` to `end`: one for theory, two
/// for a lab. They have VTOP's exact times and each day's own label, where VITian has "A1+TA1".
fn saved_periods<'a>(
    of_course: &[&'a TimetableSlot],
    weekday: Weekday,
    start: i32,
    end: i32,
) -> Option<Vec<Period<'a>>> {
    let mut periods: Vec<Period<'a>> = of_course
        .iter()
        .filter(|s| Weekday::parse_word_ascii_ci(s.day.trim()) == Some(weekday))
        .filter_map(|s| {
            Some(Period {
                start: minutes(&s.start_time)?,
                end: minutes(&s.end_time)?,
                label: s.slot.clone(),
                saved: Some(s),
            })
        })
        .filter(|p| p.start >= start - SAME_CLASS && p.end <= end + SAME_CLASS)
        .collect();
    periods.sort_by_key(|p| p.start);
    let fills =
        periods.first()?.start <= start + SAME_CLASS && periods.last()?.end >= end - SAME_CLASS;
    fills.then_some(periods)
}

/// A class not saved yet. VTOP has a slot for each period of a lab, VITian one for both, so
/// "L37+L38" is split when its labels are one per period.
fn split_periods(slot_name: &str, kind: ClassKind, start: i32, end: i32) -> Vec<Period<'static>> {
    let labels: Vec<&str> = slot_name.split('+').map(str::trim).collect();
    let periods = (end - start + PERIOD / 2) / PERIOD;
    let labels = if kind == ClassKind::Lab && i32::try_from(labels.len()) == Ok(periods) {
        labels
    } else {
        vec![slot_name]
    };
    let length = (end - start) / i32::try_from(labels.len()).unwrap_or(1);
    let last = labels.len() - 1;
    (0..)
        .zip(labels.iter().enumerate())
        .map(|(n, (index, label))| Period {
            start: start + n * length,
            end: if index == last {
                end
            } else {
                start + (n + 1) * length
            },
            label: label.to_string(),
            saved: None,
        })
        .collect()
}

/// Two spellings of one block, spacing and hyphens aside ("AB2", "AB 2", "AB-2").
fn same_block(a: &str, b: &str) -> bool {
    fn chars(s: &str) -> impl Iterator<Item = char> + '_ {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
    }
    chars(a).eq(chars(b))
}

/// Splits a saved VTOP block into its block name and trailing class-group suffix (such as `"ALL"`
/// in `"CB ALL"`). A trailing number like `"2"` in `"AB 2"` is part of the block name, not a
/// suffix.
fn split_block_suffix(saved: &str) -> (&str, &str) {
    match saved.rsplit_once(char::is_whitespace) {
        Some((head, tail)) if tail.chars().any(|c| c.is_ascii_alphabetic()) => {
            (head.trim_end(), tail)
        }
        _ => (saved, ""),
    }
}

/// VITian's block as VTOP writes it: "CB" is "CB ALL" and "AB2" stays "AB 2", going by a saved
/// slot.
fn vtop_block(block: &str, saved: Option<&TimetableSlot>) -> String {
    let block = block.trim();
    let saved = saved.map_or("", |s| s.block.trim());
    if block.is_empty() || same_block(block, saved) {
        return saved.to_string();
    }
    let (name, suffix) = split_block_suffix(saved);
    if same_block(block, name) {
        saved.to_string()
    } else if suffix.is_empty() {
        block.to_string()
    } else {
        format!("{block} {suffix}")
    }
}

pub fn map_marks(
    resp: &MarksResponse,
    requested_semester: &str,
    existing: Option<&MarksData>,
    now_unix: u64,
) -> Option<MarksData> {
    if requested_semester.is_empty() {
        return None;
    }
    let saved = existing
        .filter(|e| e.semester_id == requested_semester)
        .map_or(&[][..], |e| &e.records);
    let same = |a: &MarksRecord, b: &MarksRecord| {
        a.coursecode == b.coursecode && a.coursetype == b.coursetype
    };
    let mut records: Vec<MarksRecord> = resp
        .0
        .iter()
        .flat_map(|(_, courses)| courses)
        .filter(|c| &*c.semester_sub_id == requested_semester)
        .map(|c| MarksRecord {
            serial: String::new(),
            coursecode: c.course_code.to_string(),
            coursetitle: c.course_title.to_string(),
            coursetype: full_type(&c.course_type).to_string(),
            faculity: String::new(),
            slot: c.slot_name.to_string(),
            marks: in_fixed_order(
                c.student_mark_list
                    .iter()
                    .map(|m| {
                        let scored = m.marks_given.parse::<f64>();
                        // VITian repeats the mark as its remark.
                        let echo = m.remark == m.marks_given
                            || scored.is_ok() && m.remark.parse::<f64>() == scored;
                        MarksRecordEach {
                            serial: String::new(),
                            markstitle: m.mark_title.to_string(),
                            maxmarks: short_number(&m.max_mark),
                            weightage: short_number(&m.weightage_percent),
                            status: match &*m.student_status {
                                "P" => "Present".into(),
                                "A" => "Absent".into(),
                                other => other.into(),
                            },
                            // VTOP's "17.0", unlike its other numbers.
                            scoredmark: scored
                                .map_or_else(|_| m.marks_given.to_string(), |n| format!("{n:?}")),
                            weightagemark: short_number(&m.weightage_mark_view),
                            remark: if echo {
                                String::new()
                            } else {
                                m.remark.to_string()
                            },
                        }
                    })
                    .collect(),
            ),
        })
        .collect();
    if records.is_empty() {
        return None;
    }
    in_saved_order(&mut records, saved, same);
    for (n, record) in (1..).zip(&mut records) {
        record.serial = format!("{n}");
        if let Some(was) = saved.iter().find(|s| same(s, record)) {
            record.faculity.clone_from(&was.faculity);
        }
    }
    Some(MarksData {
        records,
        semester_id: requested_semester.to_string(),
        update_time: now_unix,
    })
}

/// Names the faculty of courses [`map_marks`] had no saved one for.
pub fn fill_marks_faculty(marks: &mut MarksData, registered_courses: &RegisteredCoursesResponse) {
    let registered = registered_in(registered_courses, &marks.semester_id);
    for record in marks.records.iter_mut().filter(|r| r.faculity.is_empty()) {
        if let Some(course) = registered.iter().find(|c| {
            *c.course_code == record.coursecode && full_type(&c.course_type) == record.coursetype
        }) {
            record.faculity = course.emp_name.to_string();
        }
    }
}

/// The exam schedule. VITian gives the reporting time with the seat: until it has one, a paper
/// whose date and time stand keeps the saved reporting time.
pub fn map_exam_schedule(
    resp: &ExamScheduleResponse,
    requested_semester: &str,
    existing: Option<&ExamScheduleData>,
    now_unix: u64,
) -> Option<ExamScheduleData> {
    if requested_semester.is_empty() {
        return None;
    }
    let existing = existing.filter(|e| e.semester_id == requested_semester);
    let saved_reporting = |exam: &str, p: &ExamPaperRow| {
        existing?
            .exams
            .iter()
            .filter(|e| e.exam_type.trim() == exam)
            .flat_map(|e| &e.records)
            .find(|r| {
                r.course_id == *p.class_id
                    && r.exam_date == *p.exam_date
                    && r.exam_time == *p.exam_time
            })
            .map(|r| r.reporting_time.as_str())
    };
    let exams: Vec<PerExamScheduleRecord> = resp
        .0
        .iter()
        .map(|(exam, papers)| PerExamScheduleRecord {
            exam_type: exam.trim().to_string(),
            records: (1..)
                .zip(
                    papers
                        .iter()
                        .filter(|p| p.class_id.starts_with(requested_semester)),
                )
                .map(|(n, p)| {
                    let (seat_no, seat_location, mut reporting_time) = seat(&p.seat_no);
                    if reporting_time.is_empty() {
                        reporting_time = saved_reporting(exam.trim(), p).unwrap_or_default();
                    }
                    ExamScheduleRecord {
                        serial: format!("{n}"),
                        slot: p.slot.to_string(),
                        course_name: p.course_title.to_string(),
                        course_code: p.course_code.to_string(),
                        course_type: p.course_type.to_string(),
                        course_id: p.class_id.to_string(),
                        exam_date: or_dash(&p.exam_date),
                        exam_session: or_dash(&p.exam_session),
                        reporting_time: or_dash(reporting_time),
                        exam_time: or_dash(&p.exam_time),
                        venue: or_dash(&p.venue),
                        seat_location: or_dash(seat_location),
                        seat_no: or_dash(seat_no),
                    }
                })
                .collect(),
        })
        .filter(|group| !group.records.is_empty())
        .collect();
    (!exams.is_empty()).then(|| ExamScheduleData {
        exams,
        semester_id: requested_semester.to_string(),
        update_time: now_unix,
    })
}

/// "30/R1C6/09:30 AM" as seat, place in the room and reporting time, blank where not given.
fn seat(raw: &str) -> (&str, &str, &str) {
    let parts: Vec<&str> = raw.splitn(3, '/').map(str::trim).collect();
    match parts.as_slice() {
        [time] if minutes(time).is_some() => ("", "", time),
        [seat] => (seat, "", ""),
        [seat, place] => (seat, place, ""),
        [seat, place, time, ..] => (seat, place, time),
        [] => ("", "", ""),
    }
}

const FACULTY_ID: &str = "Faculty ID";

pub fn map_mentor(
    detail: &ProctorDetailResponse,
    messages: &ProctorMessageResponse,
    existing: Option<&MentorData>,
    now_unix: u64,
) -> Option<MentorData> {
    if detail.employee_id.is_empty() || detail.first_name.is_empty() {
        return None;
    }
    let saved = |label: &str| {
        existing?
            .details
            .iter()
            .find(|f| f.label.trim().eq_ignore_ascii_case(label))
    };
    // Another mentor's department and intercom are not this one's.
    let same_mentor = saved(FACULTY_ID).is_some_and(|f| f.value.trim() == &*detail.employee_id);
    // VTOP's labels in its order; VITian has no department or intercom.
    let details = [
        (FACULTY_ID, &*detail.employee_id),
        ("Faculty Name", &*detail.first_name),
        ("Faculty Designation", &*detail.designation),
        ("School", &*detail.school),
        ("Cabin", &*detail.cabin),
        ("Faculty Department", ""),
        ("Faculty Email", &*detail.vit_email_id),
        ("Faculty intercom", ""),
        ("Faculty Mobile Number", &*detail.mobile_number),
    ]
    .into_iter()
    .filter_map(|(label, value)| {
        if value.is_empty() {
            return saved(label).filter(|_| same_mentor).cloned();
        }
        Some(field(label, value))
    })
    .collect();
    let messages = messages
        .proctor_message
        .iter()
        .filter(|m| !m.message.is_empty())
        .map(|m| MentorMessage {
            fields: [
                ("Message", &m.message),
                ("From", &m.first_name),
                ("Posted on", &m.posted_date),
                ("Expires on", &m.expiry_date),
            ]
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(label, value)| field(label, value))
            .collect(),
        })
        .collect();
    Some(MentorData {
        details,
        messages,
        update_time: now_unix,
    })
}

fn field(label: &str, value: &str) -> ProfileField {
    ProfileField {
        label: label.to_string(),
        value: value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        for (raw, at) in [
            ("04:00 PM", Some("16:00")),
            ("12:30 pm", Some("12:30")),
            ("12:05 AM", Some("00:05")),
            ("8:00AM", Some("08:00")),
            ("17:50", Some("17:50")),
            ("13:00 PM", None),
            ("24:00", None),
            ("-", None),
        ] {
            assert_eq!(minutes(raw).map(hh_mm).as_deref(), at, "{raw}");
        }
    }

    #[test]
    fn faculty_keeps_vtops_spelling() {
        for (name, saved, kept) in [
            ("ASHA K RAO", "Asha K Rao - SENSE", "Asha K Rao - SENSE"),
            (
                "Dr. Rao Asha K",
                "Asha K. Rao - SENSE",
                "Asha K. Rao - SENSE",
            ),
            ("", "Asha K Rao - SENSE", "Asha K Rao - SENSE"),
            ("Vikram Nair", "Asha K Rao - SENSE", "Vikram Nair - SENSE"),
            ("Vikram Nair", "", "Vikram Nair"),
        ] {
            assert_eq!(faculty(name, saved), kept);
        }
    }

    #[test]
    fn statuses_in_vtops_words() {
        for (description, code, status) in [
            ("Present", "P", "Present"),
            ("ON DUTY", "O", "On Duty"),
            ("OnDuty", "O", "On Duty"),
            ("", "A", "Absent"),
            ("", "O", "On Duty"),
            ("Not Posted", "N", "Not Posted"),
        ] {
            assert_eq!(class_status(description, code), status);
        }
    }

    #[test]
    fn seats() {
        for (raw, parts) in [
            ("30/R1C6/09:30 AM", ("30", "R1C6", "09:30 AM")),
            ("//09:30 AM", ("", "", "09:30 AM")),
            ("09:30 AM", ("", "", "09:30 AM")),
            ("30", ("30", "", "")),
            ("", ("", "", "")),
        ] {
            assert_eq!(seat(raw), parts, "{raw}");
        }
    }

    #[test]
    fn labs_split_only_when_labels_fit() {
        let split = |name, kind, start, end| -> Vec<String> {
            split_periods(name, kind, start, end)
                .iter()
                .map(|p| format!("{} {}-{}", p.label, hh_mm(p.start), hh_mm(p.end)))
                .collect()
        };
        assert_eq!(
            split("L37+L38", ClassKind::Lab, 840, 940),
            ["L37 14:00-14:50", "L38 14:50-15:40"]
        );
        // Two sessions a week: which two labels are this one's is not known.
        assert_eq!(
            split("L1+L2+L37+L38", ClassKind::Lab, 840, 940),
            ["L1+L2+L37+L38 14:00-15:40"]
        );
        assert_eq!(
            split("A1+TA1", ClassKind::Theory, 480, 530),
            ["A1+TA1 08:00-08:50"]
        );
    }

    #[test]
    fn block_and_room_splits_hyphenated_blocks() {
        for (raw, parts) in [
            ("CB - 423", ("CB", "423")),
            ("AB2 - 114", ("AB2", "114")),
            ("AB-2 - 114", ("AB-2", "114")),
            ("AB - 2 - 114", ("AB - 2", "114")),
            ("AB-2-114", ("AB-2", "114")),
            ("CB - LAB-1", ("CB", "LAB-1")),
            ("NIL", ("", "NIL")),
            ("", ("", "")),
        ] {
            assert_eq!(block_and_room(raw), parts, "{raw}");
        }
    }

    #[test]
    fn blocks_follow_the_saved_ones() {
        let with_block = |block: &str| -> TimetableSlot {
            serde_json::from_value(serde_json::json!({
                "serial": "", "day": "", "slot": "", "course_code": "", "course_type": "",
                "room_no": "", "block": block, "start_time": "", "end_time": "", "name": "",
                "kind": "Lab", "faculty": ""
            }))
            .unwrap()
        };
        let cb_all = with_block("CB ALL");
        let ab_2 = with_block("AB 2");
        let ab2_all = with_block("AB2 ALL");
        let ab_2_all = with_block("AB 2 ALL");
        let corrupted = with_block("AB2 2");
        for (block, was, kept) in [
            ("CB", Some(&cb_all), "CB ALL"),
            ("", Some(&cb_all), "CB ALL"),
            ("AB1", Some(&cb_all), "AB1 ALL"),
            ("AB1", None, "AB1"),
            ("AB2", Some(&ab_2), "AB 2"),
            ("AB-2", Some(&ab_2), "AB 2"),
            ("AB 2", Some(&ab2_all), "AB2 ALL"),
            ("AB2", Some(&ab_2_all), "AB 2 ALL"),
            ("CB", Some(&ab_2), "CB"),
            ("AB2", Some(&corrupted), "AB2"),
        ] {
            assert_eq!(vtop_block(block, was), kept, "{block:?} / {was:?}");
        }
    }
}
