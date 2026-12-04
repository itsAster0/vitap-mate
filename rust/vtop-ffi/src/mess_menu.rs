//! The mess menu in use and the preview an import shows before anything is saved.
//!
//! One document is the menu ([`vmate_domain::foundations::docs::active_mess_menu`]). A spreadsheet's sheets are kept
//! in [`FILE`] when it is picked, so the Mess screen, the tab, the widget and the month's end read
//! them without the file; a PDF or photo is shown as is. Kotlin only decodes the file's zip.

#[cfg(test)]
mod tests;

use std::fs;

use serde::{Deserialize, Serialize};
use tracing::info;
use vtop_core::dates::{civil_date, day_number};

use vmate_domain::pages::mess_menu::{
    Meal, MessItem, MessMenu, MessSheet, MessTable, detect_mess_menu_month, mess_menu_year,
    parse_mess_menu,
};

use crate::now::ist;
use crate::{Core, traced_sync};
use vmate_domain::foundations::docs::{Doc, DocKind, kind_of};
use vmate_domain::policy::settings_rows::SettingChange;

const FILE: &str = "docs/mess.json";
/// The month's end shows from this many days before the menu's last day.
const ENDS_SOON: i32 = 3;

/// What a sheet's name says it is, for its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MessKind {
    Regular,
    Special,
    Veg,
}

/// Name fragments (lowercase) to kinds, first match wins; "Veg & Non-Veg" is the regular mess.
const KINDS: [(&str, MessKind); 3] = [
    ("special", MessKind::Special),
    ("non", MessKind::Regular),
    ("veg", MessKind::Veg),
];

fn kind_of_sheet(name: &str) -> MessKind {
    let lower = name.to_lowercase();
    KINDS
        .iter()
        .find(|(part, _)| lower.contains(part))
        .map_or(MessKind::Regular, |(_, kind)| *kind)
}

/// One meal's dishes on a sample day.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MealSample {
    pub meal: Meal,
    pub items: Vec<MessItem>,
}

/// One sheet of a menu being imported.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MessSheetPreview {
    pub name: String,
    pub kind: MessKind,
    /// Days of the month it lists.
    pub days: i32,
    /// Day of the month the sample is from: today's when listed, else its first.
    pub sample_day: i32,
    /// Breakfast to Dinner on [`Self::sample_day`].
    pub sample: Vec<MealSample>,
}

/// Why a file can't be saved as a table menu, or (OldMonth) what to know before saving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MessIssue {
    /// A spreadsheet with no menu in it.
    NotAMenu,
    /// A file whose sheets can't be read (.xls, .ods, anything else).
    NotXlsx,
    /// A PDF or photo: it can only be shown as is.
    Document,
    /// The menu of a month already over (1–12).
    OldMonth { menu_month: i32 },
}

/// The menu being replaced; `month` (1–12) is None for a PDF, photo or undated one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct MessReplaces {
    pub month: Option<i32>,
}

/// What an imported file would be as the mess menu. `sheets` is empty with a blocking issue.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MessPreview {
    /// 1–12, None when the menu names no month.
    pub month: Option<i32>,
    pub year: i32,
    /// Days of the month the longest sheet lists.
    pub days: i32,
    pub sheets: Vec<MessSheetPreview>,
    /// Index into `sheets`: the saved choice, else a close name, else the first.
    pub suggested: u32,
    /// Whether the samples are today's.
    pub sample_today: bool,
    pub replaces: Option<MessReplaces>,
    pub issue: Option<MessIssue>,
}

/// Where the menu in use comes from.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum MessSource {
    /// A spreadsheet read as the menu, on the picked sheet (an index into `menu.sheets`).
    Table { menu: MessMenu, sheet: u32 },
    /// A PDF or photo shown as is.
    Document,
}

/// Where the menu stands against today. Only a dated table menu leaves [`MessPhase::Ready`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MessPhase {
    Ready,
    /// The last listed day (days since 1970, India) is `days_left` days away, at most 3.
    EndsSoon {
        days_left: i32,
        last_day: i32,
    },
    /// The menu's month (1–12) is over; `remind` is false the day "Later" was tapped.
    Ended {
        menu_month: i32,
        remind: bool,
    },
    /// Its first listed day (days since 1970, India) is still ahead.
    NotStarted {
        starts_day: i32,
    },
}

/// The mess menu at a moment.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum MessToday {
    NoMenu,
    /// A spreadsheet picked before its sheets were kept here: Kotlin reads it once and passes
    /// them to [`Core::mess_menu_use`].
    Unread {
        doc: Doc,
    },
    Set {
        doc: Doc,
        source: MessSource,
        phase: MessPhase,
    },
}

/// [`FILE`]: the sheets of the spreadsheet in use and the snooze.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredMess {
    #[serde(default)]
    table: Option<StoredTable>,
    /// The day (days since 1970, India) "Later" was tapped on.
    #[serde(default)]
    snoozed_on: Option<i32>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredTable {
    doc: String,
    /// Settled when picked, so a menu read months later keeps its year.
    year: i32,
    sheets: Vec<StoredSheet>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredSheet {
    name: String,
    rows: Vec<Vec<String>>,
}

impl From<MessTable> for StoredSheet {
    fn from(table: MessTable) -> Self {
        Self {
            name: table.name,
            rows: table.rows,
        }
    }
}

impl From<&StoredSheet> for MessTable {
    fn from(sheet: &StoredSheet) -> Self {
        Self {
            name: sheet.name.clone(),
            rows: sheet.rows.clone(),
        }
    }
}

/// (year, month 1–12, day of month) in India at `at_ms`.
fn ymd(at_ms: i64) -> (i32, i32, i32) {
    let (y, m, d) = civil_date(i64::from(ist(at_ms).0));
    (y as i32, m as i32, d as i32)
}

fn epoch_day(year: i32, month: i32, day: i32) -> i32 {
    day_number(i64::from(day), i64::from(month), i64::from(year)) as i32
}

/// `saved`, else a name that matches it loosely ("special" for "Special Mess"), else the first.
fn pick_sheet<'a>(names: impl Iterator<Item = &'a str> + Clone, saved: Option<&str>) -> usize {
    let Some(saved) = saved else { return 0 };
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let wanted = squash(saved);
    names
        .clone()
        .position(|n| n == saved)
        .or_else(|| {
            names.clone().position(|n| {
                let n = squash(n);
                !n.is_empty() && !wanted.is_empty() && (n.contains(&wanted) || wanted.contains(&n))
            })
        })
        .unwrap_or(0)
}

/// Reads `tables` (None: the file has no readable sheets) of file `file_name` as the menu it
/// would be at `now_ms`.
pub(crate) fn preview_of(
    tables: Option<Vec<MessTable>>,
    file_name: &str,
    now_ms: i64,
    saved_sheet: Option<&str>,
    replaces: Option<MessReplaces>,
) -> MessPreview {
    let (now_year, now_month, now_day) = ymd(now_ms);
    let blocked = |issue| MessPreview {
        month: None,
        year: now_year,
        days: 0,
        sheets: Vec::new(),
        suggested: 0,
        sample_today: false,
        replaces,
        issue: Some(issue),
    };
    if matches!(kind_of(file_name), DocKind::Pdf | DocKind::Image) {
        return blocked(MessIssue::Document);
    }
    let Some(tables) = tables else {
        return blocked(MessIssue::NotXlsx);
    };
    let year = mess_menu_year(
        detect_mess_menu_month(&tables),
        file_name,
        now_year,
        now_month,
    );
    let Ok(menu) = parse_mess_menu(tables, Some(year)) else {
        return blocked(MessIssue::NotAMenu);
    };
    let this_month = menu.month == Some(now_month) && year == now_year;
    let sample_today = this_month && menu.sheets.iter().all(|s| s.has_day(now_day));
    let sheets: Vec<MessSheetPreview> = menu
        .sheets
        .iter()
        .map(|sheet| {
            let sample_day = if sample_today {
                now_day
            } else {
                sheet.days.first().map_or(1, |d| d.day)
            };
            MessSheetPreview {
                name: sheet.name.clone(),
                kind: kind_of_sheet(&sheet.name),
                days: sheet.days.len() as i32,
                sample_day,
                sample: Meal::ALL
                    .into_iter()
                    .map(|meal| MealSample {
                        meal,
                        items: sheet.items_for(sample_day, meal),
                    })
                    .collect(),
            }
        })
        .collect();
    let old = menu
        .month
        .filter(|m| (year, *m) < (now_year, now_month))
        .map(|menu_month| MessIssue::OldMonth { menu_month });
    MessPreview {
        month: menu.month,
        year,
        days: sheets.iter().map(|s| s.days).max().unwrap_or(0),
        suggested: pick_sheet(sheets.iter().map(|s| s.name.as_str()), saved_sheet) as u32,
        sheets,
        sample_today,
        replaces,
        issue: old,
    }
}

/// Where `sheet` of `menu` stands on `today` (days since 1970, India).
fn phase_of(menu: &MessMenu, sheet: &MessSheet, today: i32, snoozed_on: Option<i32>) -> MessPhase {
    let (Some(year), Some(month), Some(first), Some(last)) =
        (menu.year, menu.month, sheet.days.first(), sheet.days.last())
    else {
        return MessPhase::Ready;
    };
    let first = epoch_day(year, month, first.day);
    let last = epoch_day(year, month, last.day);
    if today < first {
        MessPhase::NotStarted { starts_day: first }
    } else if today > last {
        MessPhase::Ended {
            menu_month: month,
            remind: snoozed_on.is_none_or(|d| d < today),
        }
    } else if last - today <= ENDS_SOON {
        MessPhase::EndsSoon {
            days_left: last - today,
            last_day: last,
        }
    } else {
        MessPhase::Ready
    }
}

/// The menu `active` at `at_ms`, from what [`FILE`] keeps.
pub(crate) fn today_of(
    active: Option<Doc>,
    stored: &StoredMess,
    saved_sheet: Option<&str>,
    at_ms: i64,
) -> MessToday {
    let Some(doc) = active else {
        return MessToday::NoMenu;
    };
    let table = stored.table.as_ref().filter(|t| t.doc == doc.id);
    let Some(table) = table else {
        return if doc.kind == DocKind::Spreadsheet {
            MessToday::Unread { doc }
        } else {
            MessToday::Set {
                doc,
                source: MessSource::Document,
                phase: MessPhase::Ready,
            }
        };
    };
    let tables = table.sheets.iter().map(MessTable::from).collect();
    let Ok(menu) = parse_mess_menu(tables, Some(table.year)) else {
        // Kept only after it parsed; a changed parser that refuses it shows the file instead.
        return MessToday::Set {
            doc,
            source: MessSource::Document,
            phase: MessPhase::Ready,
        };
    };
    let sheet = pick_sheet(menu.sheets.iter().map(|s| s.name.as_str()), saved_sheet);
    let phase = menu.sheets.get(sheet).map_or(MessPhase::Ready, |s| {
        phase_of(&menu, s, ist(at_ms).0, stored.snoozed_on)
    });
    MessToday::Set {
        doc,
        source: MessSource::Table {
            menu,
            sheet: sheet as u32,
        },
        phase,
    }
}

#[uniffi::export]
impl Core {
    /// What file `file_name` would be as the mess menu at `now_ms`, from its decoded `tables`
    /// (None when it has no readable sheets). Nothing is saved.
    pub fn preview_mess_menu(
        &self,
        flow: String,
        tables: Option<Vec<MessTable>>,
        file_name: String,
        now_ms: i64,
    ) -> MessPreview {
        let replaces = match self.mess_today(flow.clone(), now_ms) {
            MessToday::NoMenu => None,
            MessToday::Set {
                source: MessSource::Table { menu, .. },
                ..
            } => Some(MessReplaces { month: menu.month }),
            _ => Some(MessReplaces { month: None }),
        };
        let saved = self.settings().mess_sheet;
        let preview = preview_of(tables, &file_name, now_ms, saved.as_deref(), replaces);
        info!(
            sheets = preview.sheets.len(),
            month = preview.month,
            issue = ?preview.issue,
            flow,
            "mess preview"
        );
        preview
    }

    /// Makes document `doc_id` the mess menu, the only one, with its decoded `tables` (None for
    /// a PDF or photo) and the picked `sheet` (None keeps the saved choice).
    pub fn mess_menu_use(
        &self,
        flow: String,
        doc_id: String,
        tables: Option<Vec<MessTable>>,
        sheet: Option<String>,
    ) -> Vec<Doc> {
        let docs = self.doc_set_mess_menu(flow.clone(), doc_id.clone(), true);
        let name = docs
            .iter()
            .find(|d| d.id == doc_id)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        let (now_year, now_month, _) = ymd(self.schedule.runtime.clock().now_ms());
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("mess_menu_use", &flow, || {
            let mut stored: StoredMess = self.read(FILE).unwrap_or_default();
            stored.table = tables.map(|tables| StoredTable {
                doc: doc_id.clone(),
                year: mess_menu_year(detect_mess_menu_month(&tables), &name, now_year, now_month),
                sheets: tables.into_iter().map(StoredSheet::from).collect(),
            });
            stored.snoozed_on = None;
            fs::create_dir_all(self.at("docs"))?;
            self.write_plain(FILE, &stored);
            info!(table = stored.table.is_some(), "mess menu set");
            Ok(())
        });
        if sheet.is_some() {
            self.settings.set(SettingChange::MessSheet { value: sheet });
        }
        docs
    }

    /// The mess menu at `at_ms` (unix ms).
    pub fn mess_today(&self, flow: String, at_ms: i64) -> MessToday {
        let active = self.docs_active_mess_menu(flow);
        let stored: StoredMess = self.read(FILE).unwrap_or_default();
        today_of(
            active,
            &stored,
            self.settings().mess_sheet.as_deref(),
            at_ms,
        )
    }

    /// "Later" on the month's end, tapped at `at_ms`: hidden for the rest of that day.
    pub fn mess_snooze(&self, flow: String, at_ms: i64) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("mess_snooze", &flow, || {
            let mut stored: StoredMess = self.read(FILE).unwrap_or_default();
            stored.snoozed_on = Some(ist(at_ms).0);
            fs::create_dir_all(self.at("docs"))?;
            self.write_plain(FILE, &stored);
            Ok(())
        });
    }
}
