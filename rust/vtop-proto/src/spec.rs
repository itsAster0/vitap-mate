//! Every signed-in read page, once: its name and arguments (as the app sends them to the
//! engine's `POST /engine/fetch`), the app's cache file, and how to fetch and parse it. A new
//! read page is one [`PageSpec`] here, listed in [`each`], plus its parser: vtop-client runs it
//! (`VtopClient::fetch`), the engine serves everything in [`each`], and the app fetches and
//! caches it by its spec. Names, arguments and files are what old apps and the deployed
//! engine already use; never rename one.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::VtopResult;
use crate::http::{Request, Response};
use crate::inputs::{BiometricDate, CourseId, CourseType, SemesterId};
use crate::machine::{Machine, Signed, Step, signed_page};
use crate::outing::{self, OutingKind};
use crate::parser::{
    attendance, biometric, course_page, exam_schedule, faculty, grade_history, grades, hostel,
    marks, mentor, profile, timetable,
};
use crate::types::{
    AcademicCalendarData, AttendanceData, BiometricData, CoursePageClasses, CoursePageCourses,
    CoursePageDetail, ExamScheduleData, FacultyDetailData, FacultyDirectoryData,
    FullAttendanceData, GeneralOutingData, GradeDetailsData, GradeHistoryData, GradeViewData,
    MarksData, MentorData, SemesterData, StudentProfile, TimetableData, WeekendOutingData,
};
use crate::{course_pages, pages};

/// A page's arguments as they travel: the semester (None for a page not kept per semester)
/// and [`PageSpec::args`] by name.
#[derive(Debug, Clone, Copy, Default)]
pub struct Query<'a> {
    pub semester: Option<&'a str>,
    pub args: &'a [(&'a str, &'a str)],
}

impl Query<'static> {
    pub const NONE: Self = Query {
        semester: None,
        args: &[],
    };
}

impl<'a> Query<'a> {
    pub fn for_semester(semester: &'a str) -> Self {
        Self {
            semester: Some(semester),
            args: &[],
        }
    }

    fn semester_id(&self) -> VtopResult<SemesterId> {
        SemesterId::parse(self.semester.unwrap_or_default())
    }

    fn arg(&self, name: &str) -> &'a str {
        self.args
            .iter()
            .find(|(key, _)| *key == name)
            .map_or("", |(_, value)| *value)
    }
}

pub type BoxMachine<T> = Box<dyn Machine<Output = T> + Send>;

/// A page's machine, built once signed in, stamped with `now_unix`.
pub type Start<T> = Box<dyn FnOnce(Signed, u64) -> BoxMachine<T> + Send>;

pub struct PageSpec<T> {
    pub name: &'static str,
    pub args: &'static [&'static str],
    /// The app's copy, under `pages/` (`pages/<semester>/` for a semester's page); for a page
    /// kept per course, class or day, the folder of `<key>.json` files.
    pub file: &'static str,
    /// Checks the arguments (before any sign-in), then gives the machine.
    pub build: fn(&Query) -> VtopResult<Start<T>>,
    /// True when the parsed result holds no meaningful data (used to warn on
    /// large 200 OK HTML responses that parse empty after a VTOP layout change).
    pub is_empty: fn(&T) -> bool,
}

/// Each [`PageSpec`] in turn, for a list of every page (the engine's). Pages are read back too
/// (the phone's cache, older apps), hence `DeserializeOwned`.
pub trait Visit {
    fn page<T: Serialize + DeserializeOwned + Send + 'static>(
        &mut self,
        spec: &'static PageSpec<T>,
    );
}

pub fn each(visit: &mut impl Visit) {
    visit.page(&SEMESTERS);
    visit.page(&ATTENDANCE);
    visit.page(&FULL_ATTENDANCE);
    visit.page(&TIMETABLE);
    visit.page(&MARKS);
    visit.page(&EXAM_SCHEDULE);
    visit.page(&GRADES);
    visit.page(&ACADEMIC_CALENDAR);
    visit.page(&GRADE_DETAILS);
    visit.page(&GRADE_HISTORY);
    visit.page(&BIOMETRIC);
    visit.page(&PROFILE);
    visit.page(&MENTOR);
    visit.page(&GENERAL_OUTING);
    visit.page(&WEEKEND_OUTING);
    visit.page(&COURSE_PAGE_COURSES);
    visit.page(&COURSE_PAGE_CLASSES);
    visit.page(&COURSE_PAGE_DETAIL);
    visit.page(&VACATION_OUTING);
    visit.page(&FACULTY_DIRECTORY);
    visit.page(&FACULTY_DETAIL);
}

/// Each spec's name, in [`each`]'s order.
pub fn names() -> Vec<&'static str> {
    struct Names(Vec<&'static str>);

    impl Visit for Names {
        fn page<T: Serialize + Send + 'static>(&mut self, spec: &'static PageSpec<T>) {
            self.0.push(spec.name);
        }
    }

    let mut names = Names(Vec::new());
    each(&mut names);
    names.0
}

pub const SEMESTERS: PageSpec<SemesterData> = PageSpec {
    name: "semesters",
    args: &[],
    file: "semesters.json",
    build: |_| {
        Ok(one(
            (),
            |s, _| pages::semesters(s),
            |page, _, now| timetable::parse_semid_timetable(page, now),
        ))
    },
    is_empty: |d| d.semesters.is_empty(),
};

pub const ATTENDANCE: PageSpec<AttendanceData> = PageSpec {
    name: "attendance",
    args: &[],
    file: "attendance.json",
    build: |q| {
        Ok(one(
            q.semester_id()?,
            pages::attendance,
            |page, sem, now| attendance::parse_attendance(page, sem.as_str(), now),
        ))
    },
    is_empty: |d| d.records.is_empty(),
};

pub const FULL_ATTENDANCE: PageSpec<FullAttendanceData> = PageSpec {
    name: "full_attendance",
    args: &["course_id", "course_type"],
    file: "attendance_detail",
    build: |q| {
        let input = (
            q.semester_id()?,
            CourseId::parse(q.arg("course_id"))?,
            CourseType::parse(q.arg("course_type"))?,
        );
        Ok(one(
            input,
            |s, (sem, course, kind)| pages::full_attendance(s, sem, course, kind),
            |page, (sem, course, kind), now| {
                attendance::parse_full_attendance(
                    page,
                    sem.as_str(),
                    course.as_str(),
                    kind.as_str(),
                    now,
                )
            },
        ))
    },
    is_empty: |d| d.records.is_empty(),
};

pub const TIMETABLE: PageSpec<TimetableData> = PageSpec {
    name: "timetable",
    args: &[],
    file: "timetable.json",
    build: |q| {
        Ok(one(q.semester_id()?, pages::timetable, |page, sem, now| {
            timetable::parse_timetable(page, sem.as_str(), now)
        }))
    },
    is_empty: |d| d.slots.is_empty(),
};

pub const MARKS: PageSpec<MarksData> = PageSpec {
    name: "marks",
    args: &[],
    file: "marks.json",
    build: |q| {
        Ok(one(q.semester_id()?, pages::marks, |page, sem, now| {
            marks::parse_marks(page, sem.as_str(), now)
        }))
    },
    is_empty: |d| d.records.is_empty(),
};

pub const EXAM_SCHEDULE: PageSpec<ExamScheduleData> = PageSpec {
    name: "exam_schedule",
    args: &[],
    file: "exam_schedule.json",
    build: |q| {
        Ok(one(
            q.semester_id()?,
            pages::exam_schedule,
            |page, sem, now| exam_schedule::parse_schedule(page, sem.as_str(), now),
        ))
    },
    is_empty: |d| d.exams.is_empty(),
};

pub const GRADES: PageSpec<GradeViewData> = PageSpec {
    name: "grades",
    args: &[],
    file: "grades.json",
    build: |q| {
        Ok(one(
            q.semester_id()?,
            pages::grade_view,
            |page, sem, now| grades::parse_grade_view(page, sem.as_str(), now),
        ))
    },
    is_empty: |d| d.courses.is_empty() && d.semesters.is_empty(),
};

/// The month list, then one request per month.
pub const ACADEMIC_CALENDAR: PageSpec<AcademicCalendarData> = PageSpec {
    name: "academic_calendar",
    args: &[],
    file: "calendar.json",
    build: |q| {
        let semester = q.semester_id()?;
        Ok(Box::new(move |s, now| -> BoxMachine<_> {
            Box::new(pages::AcademicCalendar::new(s, semester, now))
        }))
    },
    is_empty: |d| d.entries.is_empty(),
};

pub const GRADE_DETAILS: PageSpec<GradeDetailsData> = PageSpec {
    name: "grade_details",
    args: &["course_id"],
    file: "grade_details",
    build: |q| {
        let input = (q.semester_id()?, CourseId::parse(q.arg("course_id"))?);
        Ok(one(
            input,
            |s, (sem, course)| pages::grade_view_details(s, sem, course),
            |page, (sem, course), now| {
                grades::parse_grade_view_details(page, sem.as_str(), course.as_str(), now)
            },
        ))
    },
    is_empty: |d| d.marks.is_empty() && d.grade_ranges.is_empty(),
};

pub const GRADE_HISTORY: PageSpec<GradeHistoryData> = PageSpec {
    name: "grade_history",
    args: &[],
    file: "grade_history.json",
    build: |_| {
        Ok(one(
            (),
            |s, _| pages::grade_history(s),
            |page, _, now| grade_history::parse_grade_history(page, now),
        ))
    },
    is_empty: |d| d.records.is_empty() && d.student.reg_no.is_empty(),
};

pub const BIOMETRIC: PageSpec<BiometricData> = PageSpec {
    name: "biometric",
    args: &["date"],
    file: "biometric",
    build: |q| {
        Ok(one(
            BiometricDate::parse(q.arg("date"))?,
            pages::biometric,
            |page, date, now| biometric::parse_biometric(page, date.as_str(), now),
        ))
    },
    is_empty: |d| d.records.is_empty(),
};

pub const PROFILE: PageSpec<StudentProfile> = PageSpec {
    name: "profile",
    args: &[],
    file: "profile.json",
    build: |_| {
        Ok(one(
            (),
            |s, _| pages::profile(s),
            |page, _, now| profile::parse_profile(page, now),
        ))
    },
    is_empty: |d| d.name.is_empty() && d.sections.is_empty(),
};

/// The mentor's details, then their messages.
pub const MENTOR: PageSpec<MentorData> = PageSpec {
    name: "mentor",
    args: &[],
    file: "mentor.json",
    build: |_| {
        Ok(Box::new(|s, now| {
            Pages::boxed(
                vec![pages::mentor_details(&s), pages::mentor_messages(&s)],
                move |found| mentor::parse_mentor(nth(&found, 0), nth(&found, 1), now),
            )
        }))
    },
    is_empty: |d| d.details.is_empty() && d.messages.is_empty(),
};

pub const GENERAL_OUTING: PageSpec<GeneralOutingData> = PageSpec {
    name: "general_outing",
    args: &[],
    file: "outing_general.json",
    build: |_| {
        Ok(outing_list(
            OutingKind::General,
            hostel::parse_general_outing,
        ))
    },
    is_empty: |d| d.records.is_empty() && d.student.is_none() && d.notice.is_empty(),
};

pub const WEEKEND_OUTING: PageSpec<WeekendOutingData> = PageSpec {
    name: "weekend_outing",
    args: &[],
    file: "outing_weekend.json",
    build: |_| {
        Ok(outing_list(
            OutingKind::Weekend,
            hostel::parse_weekend_outing,
        ))
    },
    is_empty: |d| d.records.is_empty() && d.student.is_none() && d.notice.is_empty(),
};

/// VTOP's "Vacation Request": the general outing's page with longer stays.
pub const VACATION_OUTING: PageSpec<GeneralOutingData> = PageSpec {
    name: "vacation_outing",
    args: &[],
    file: "outing_vacation.json",
    build: |_| {
        Ok(outing_list(
            OutingKind::Vacation,
            hostel::parse_vacation_outing,
        ))
    },
    is_empty: |d| d.records.is_empty() && d.student.is_none() && d.notice.is_empty(),
};

pub const COURSE_PAGE_COURSES: PageSpec<CoursePageCourses> = PageSpec {
    name: "course_page_courses",
    args: &[],
    file: "course_page.json",
    build: |q| {
        Ok(one(
            q.semester_id()?,
            course_pages::courses,
            |page, sem, now| course_page::parse_courses(page, sem.as_str(), now),
        ))
    },
    is_empty: |d| d.courses.is_empty(),
};

pub const COURSE_PAGE_CLASSES: PageSpec<CoursePageClasses> = PageSpec {
    name: "course_page_classes",
    args: &["course_id"],
    file: "course_page/classes",
    build: |q| {
        let input = (
            q.semester_id()?,
            course_pages::plain_id(q.arg("course_id"), "course id")?.to_string(),
        );
        Ok(one(
            input,
            |s, (sem, course)| course_pages::classes(s, sem, course),
            |page, (sem, course), now| course_page::parse_classes(page, sem.as_str(), course, now),
        ))
    },
    is_empty: |d| d.classes.is_empty(),
};

pub const COURSE_PAGE_DETAIL: PageSpec<CoursePageDetail> = PageSpec {
    name: "course_page_detail",
    args: &["erp_id", "class_id"],
    file: "course_page/plan",
    build: |q| {
        let input = (
            q.semester_id()?,
            course_pages::plain_id(q.arg("erp_id"), "faculty id")?.to_string(),
            course_pages::plain_id(q.arg("class_id"), "class id")?.to_string(),
        );
        Ok(one(
            input,
            |s, (sem, erp, class)| course_pages::detail(s, sem, erp, class),
            |page, (sem, erp, _), now| course_page::parse_detail(page, sem.as_str(), erp, now),
        ))
    },
    is_empty: |d| d.lectures.is_empty() && d.class.course_code.is_empty(),
};

/// VTOP's faculty directory: activates the Faculty Info menu, then posts an empty `empId` search.
pub const FACULTY_DIRECTORY: PageSpec<FacultyDirectoryData> = PageSpec {
    name: "faculty_directory",
    args: &[],
    file: "faculty.json",
    build: |_| {
        Ok(Box::new(|s, now| {
            Pages::boxed(
                vec![pages::faculty_menu(&s), pages::faculty_directory(&s, now)],
                move |found| {
                    let parsed = faculty::parse_faculty_directory(nth(&found, 1), now);
                    if parsed.entries.is_empty() {
                        faculty::parse_faculty_directory(nth(&found, 0), now)
                    } else {
                        parsed
                    }
                },
            )
        }))
    },
    is_empty: |d| d.entries.is_empty(),
};

/// One faculty member's details: cabin, email, research area, open hours and optional photo.
pub const FACULTY_DETAIL: PageSpec<FacultyDetailData> = PageSpec {
    name: "faculty_detail",
    args: &["emp_id"],
    file: "faculty",
    build: |q| {
        let emp_id = course_pages::plain_id(q.arg("emp_id"), "faculty id")?.to_string();
        Ok(Box::new(move |s, now| {
            let request = pages::faculty_detail(&s, &emp_id, now);
            Pages::boxed(vec![request], move |found| {
                faculty::parse_faculty_detail(nth(&found, 0), &emp_id, now)
            })
        }))
    },
    is_empty: |d| {
        d.name.is_empty()
            && d.email.is_empty()
            && d.cabin.is_empty()
            && d.open_hours.is_empty()
            && d.extra.is_empty()
    },
};

/// A page of one request, `parse`d with the checked arguments `input`.
fn one<I: Send + 'static, T: 'static>(
    input: I,
    request: fn(&Signed, &I) -> Request,
    parse: fn(&str, &I, u64) -> T,
) -> Start<T> {
    Box::new(move |s, now| {
        let request = request(&s, &input);
        Pages::boxed(vec![request], move |found| {
            parse(nth(&found, 0), &input, now)
        })
    })
}

/// An outing list, its request stamped with the time (`x`) as VTOP's page does.
fn outing_list<T: 'static>(kind: OutingKind, parse: fn(&str, u64) -> T) -> Start<T> {
    Box::new(move |s, now| {
        Pages::boxed(vec![outing::list(&s, kind, now)], move |found| {
            parse(nth(&found, 0), now)
        })
    })
}

fn nth(pages: &[String], n: usize) -> &str {
    pages.get(n).map_or("", String::as_str)
}

/// Signed-in requests sent in turn, their pages read with [`signed_page`] and parsed together.
struct Pages<T> {
    requests: std::vec::IntoIter<Request>,
    found: Vec<String>,
    parse: Option<Box<dyn FnOnce(Vec<String>) -> T + Send>>,
}

impl<T: 'static> Pages<T> {
    fn boxed(
        requests: Vec<Request>,
        parse: impl FnOnce(Vec<String>) -> T + Send + 'static,
    ) -> BoxMachine<T> {
        Box::new(Self {
            requests: requests.into_iter(),
            found: Vec::new(),
            parse: Some(Box::new(parse)),
        })
    }
}

impl<T> Machine for Pages<T> {
    type Output = T;

    fn start(&mut self) -> Step<T> {
        match (self.requests.next(), self.parse.take()) {
            (Some(request), parse) => {
                self.parse = parse;
                Step::Send(request)
            }
            (None, Some(parse)) => Step::Done(Ok(parse(std::mem::take(&mut self.found)))),
            (None, None) => Step::Done(Err(crate::VtopError::ConfigurationError(
                "machine started twice".into(),
            ))),
        }
    }

    fn feed(&mut self, response: Response) -> Step<T> {
        match signed_page(&response) {
            Ok(page) => {
                self.found.push(page);
                self.start()
            }
            Err(error) => Step::Done(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `name args file` line per spec, args comma-joined (`-` for none).
    struct Contract(Vec<String>);

    impl Visit for Contract {
        fn page<T: Serialize + Send + 'static>(&mut self, spec: &'static PageSpec<T>) {
            let args = if spec.args.is_empty() {
                "-".to_string()
            } else {
                spec.args.join(",")
            };
            self.0.push(format!("{} {args} {}", spec.name, spec.file));
        }
    }

    fn signed() -> Signed {
        Signed {
            base_url: "https://vtop.example".into(),
            csrf: "c".into(),
            registration_number: "22BCE0001".into(),
        }
    }

    fn page(html: &str) -> Response {
        Response {
            status: 200,
            headers: Vec::new(),
            url: "https://vtop.example/vtop/x".into(),
            body: html.as_bytes().to_vec(),
        }
    }

    #[test]
    fn every_page_named_once() {
        let mut names = names();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    /// Old apps and the deployed engine use each spec's name, args and file, so the checked-in
    /// list only grows at its end.
    #[test]
    fn specs_keep_their_contract() {
        let mut contract = Contract(Vec::new());
        each(&mut contract);
        let snapshot: Vec<&str> = include_str!("../tests/spec_contract.txt")
            .lines()
            .filter(|line| !line.is_empty())
            .collect();
        for (at, line) in snapshot.iter().enumerate() {
            assert_eq!(
                contract.0.get(at).map(String::as_str),
                Some(*line),
                "spec line {} changed or removed: never rename or drop a spec's name, args or \
                 file (old apps and the deployed engine use them); new specs go at the end of \
                 spec::each",
                at + 1,
            );
        }
        let added = contract.0.get(snapshot.len()..).unwrap_or_default();
        assert!(
            added.is_empty(),
            "new specs: append these lines to vtop-proto/tests/spec_contract.txt in the same \
             change:\n{}",
            added.join("\n"),
        );
    }

    #[test]
    fn bad_arguments_fail_before_any_request() {
        let date = Query {
            semester: None,
            args: &[("date", "2026-10-20")],
        };
        assert!((BIOMETRIC.build)(&date).is_err());
        assert!((ATTENDANCE.build)(&Query::NONE).is_err());
        let class = Query {
            semester: Some("AP1"),
            args: &[("erp_id", "1"), ("class_id", "../x")],
        };
        assert!((COURSE_PAGE_DETAIL.build)(&class).is_err());
    }

    #[test]
    fn mentor_asks_for_both_pages_then_parses() {
        let mut machine = (MENTOR.build)(&Query::NONE).unwrap()(signed(), 1_700_000_000);
        assert!(
            matches!(machine.start(), Step::Send(ref r) if r.url.ends_with("/viewProctorDetails"))
        );
        assert!(
            matches!(machine.feed(page("<table></table>")), Step::Send(ref r) if r.url.ends_with("/viewMessagesSendByProctor"))
        );
        assert!(matches!(
            machine.feed(page("<table></table>")),
            Step::Done(Ok(data)) if data.update_time == 1_700_000_000
        ));
    }

    #[test]
    fn one_page_sends_the_request_it_always_did() {
        let mut machine =
            (TIMETABLE.build)(&Query::for_semester("AP2026")).unwrap()(signed(), 1_700_000_042);
        let Step::Send(request) = machine.start() else {
            panic!("no request");
        };
        assert_eq!(
            request.url,
            "https://vtop.example/vtop/processViewTimeTable"
        );
        assert_eq!(
            request.body,
            b"_csrf=c&semesterSubId=AP2026&authorizedID=22BCE0001"
        );
        assert!(
            matches!(machine.feed(page("<html></html>")), Step::Done(Ok(data)) if data.semester_id == "AP2026" && data.update_time == 1_700_000_042)
        );
    }
}
