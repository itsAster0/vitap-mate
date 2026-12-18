use std::rc::Rc;

use mlua::{Error, Function, Lua, Result, Table};
use vtop_proto::{dates, http};

use crate::ScriptClock;

fn clock_minutes(raw: String) -> Option<u32> {
    let s = raw.trim().to_ascii_uppercase();
    let (time, pm) = if let Some(t) = s.strip_suffix("PM") {
        (t, Some(true))
    } else if let Some(t) = s.strip_suffix("AM") {
        (t, Some(false))
    } else {
        (s.as_str(), None)
    };
    let (h, m) = time.trim_end().split_once(':')?;
    if !(1..=2).contains(&h.len())
        || m.len() != 2
        || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let mut hour = h.parse::<u32>().ok()?;
    let minute = m.parse::<u32>().ok()?;
    if let Some(pm) = pm {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + u32::from(pm) * 12;
    }
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn vtop_date(s: String) -> Option<i64> {
    let s = s.trim();
    if let Some(day) = dates::parse_iso_date(s) {
        return Some(day);
    }
    let mut parts = s.split(['/', '-', ' ']);
    let d = parts.next()?.parse::<i64>().ok()?;
    let m = parts.next()?;
    let m = m
        .parse::<i64>()
        .ok()
        .or_else(|| dates::parse_month_ascii_ci(m).map(i64::from))?;
    let y = parts.next()?.parse::<i32>().ok()?.into();
    (parts.next().is_none() && (1..=dates::days_in_month(y, m)?).contains(&d))
        .then(|| dates::day_number(d, m, y))
}

pub(super) fn library(lua: &Lua, clock: Rc<dyn ScriptClock>) -> Result<Table> {
    let time = lua.create_table()?;
    time.set("parse_clock", Function::wrap_raw(clock_minutes))?;
    time.set("parse_vtop_date", Function::wrap_raw(vtop_date))?;
    time.set(
        "format_clock",
        Function::wrap(|minute: u32| {
            if minute >= 1440 {
                return Err(Error::runtime("invalid clock minute"));
            }
            Ok(format!("{:02}:{:02}", minute / 60, minute % 60))
        }),
    )?;
    let now = clock.clone();
    time.set("now_ms", Function::wrap_raw(move || now.now_ms()))?;
    let now = clock.clone();
    time.set(
        "now_secs",
        Function::wrap_raw(move || now.now_ms().div_euclid(1000)),
    )?;
    let now = clock.clone();
    time.set(
        "ist_today",
        Function::wrap_raw(move || dates::ist_day_from_secs(now.now_ms().div_euclid(1000))),
    )?;
    time.set(
        "ist_day_and_minute",
        lua.create_function(move |_, ms: Option<i64>| {
            let ms = ms.unwrap_or_else(|| clock.now_ms());
            ms.checked_add(dates::IST_OFFSET_MS)
                .ok_or_else(|| Error::runtime("timestamp out of range"))?;
            Ok(dates::ist_day_and_minute(ms))
        })?,
    )?;
    // Narrow day numbers to bound all intermediate arithmetic in dates.
    time.set(
        "ist_unix_ms",
        Function::wrap_raw(|day: i32, minute| dates::ist_unix_ms(day.into(), minute)),
    )?;
    time.set(
        "day_number",
        Function::wrap(|day: i64, month: i64, year: i32| {
            let year = i64::from(year);
            if !dates::days_in_month(year, month).is_some_and(|n| (1..=n).contains(&day)) {
                return Err(Error::runtime("invalid calendar date"));
            }
            Ok(dates::day_number(day, month, year))
        }),
    )?;
    time.set(
        "civil_date",
        Function::wrap_raw(|day: i32| dates::civil_date(day.into())),
    )?;
    time.set(
        "iso_date",
        Function::wrap_raw(|day: i32| dates::iso_date(day.into())),
    )?;
    time.set(
        "parse_iso",
        Function::wrap_raw(|s: String| dates::parse_iso_date(&s)),
    )?;
    time.set(
        "weekday",
        Function::wrap_raw(|day: i32| dates::weekday(day.into()).iso()),
    )?;
    time.set("days_in_month", Function::wrap_raw(dates::days_in_month))?;
    time.set(
        "parse_month",
        Function::wrap_raw(|s: String| dates::parse_month_prefix_ci(&s)),
    )?;
    time.set("http_date", Function::wrap_raw(http::http_date))?;
    Ok(time)
}
