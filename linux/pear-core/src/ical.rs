//! A small iCalendar (`.ics`) reader for the menu bar calendar: events with their times, plus
//! repeating events (`RRULE`: daily, weekly, monthly, yearly, with interval, count, until, weekdays).
//!
//! Times stay as civil date-times together with the zone they were written in, and the caller (which has
//! a time-zone database) turns them into local time. Expansion works on those civil times.

/// A date and time on the calendar, with no zone attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Civil {
    pub y: i32,
    pub m: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

impl Civil {
    pub fn date(y: i32, m: u32, d: u32) -> Civil {
        Civil { y, m, d, h: 0, mi: 0, s: 0 }
    }

    /// Days since 1970-01-01.
    pub fn days(&self) -> i64 {
        days_from_civil(self.y, self.m, self.d)
    }

    /// Seconds since 1970-01-01 00:00 on this calendar (not a real UTC instant).
    pub fn secs(&self) -> i64 {
        self.days() * 86_400 + self.h as i64 * 3600 + self.mi as i64 * 60 + self.s as i64
    }

    pub fn from_secs(secs: i64) -> Civil {
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        Civil { y, m, d, h: (rem / 3600) as u32, mi: (rem % 3600 / 60) as u32, s: (rem % 60) as u32 }
    }

    /// 0 = Sunday .. 6 = Saturday.
    pub fn weekday(&self) -> u32 {
        (self.days() + 4).rem_euclid(7) as u32
    }

    fn with_date(&self, y: i32, m: u32, d: u32) -> Civil {
        Civil { y, m, d, ..*self }
    }
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((y + if m <= 2 { 1 } else { 0 }) as i32, m as u32, d as u32)
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32
}

/// The zone a time was written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Zone {
    Floating,
    Utc,
    Named(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawTime {
    pub civil: Civil,
    pub zone: Zone,
    pub all_day: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    /// The last allowed start; `true` when it was a plain date, which includes that whole day.
    pub until: Option<(Civil, bool)>,
    /// (ordinal, weekday 0=Sunday); ordinal 0 means "every".
    pub by_day: Vec<(i32, u32)>,
    pub by_month_day: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub start: RawTime,
    pub end: RawTime,
    pub rule: Option<Rule>,
    pub exdates: Vec<Civil>,
    pub recurrence_id: Option<Civil>,
}

#[derive(Clone, Debug, Default)]
pub struct Parsed {
    pub name: Option<String>,
    pub events: Vec<RawEvent>,
}

// ---- parsing ---------------------------------------------------------------------------------

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        if (raw.starts_with(' ') || raw.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&raw[1..]);
        } else {
            lines.push(raw.to_string());
        }
    }
    lines
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits `NAME;PARAM=V:value` into (name, params, value), ignoring `:` inside quotes.
fn split_property(line: &str) -> Option<(String, Vec<(String, String)>, String)> {
    let mut in_quotes = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.to_ascii_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('=').map(|(k, v)| (k.to_ascii_uppercase(), v.trim_matches('"').to_string())))
        .collect();
    Some((name, params, value.to_string()))
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn parse_civil(value: &str) -> Option<(Civil, bool, bool)> {
    // (civil, has_time, utc)
    let v = value.trim();
    let digits = |s: &str| s.parse::<u32>().ok();
    if v.len() < 8 || !v.is_char_boundary(8) {
        return None;
    }
    let (y, m, d) = (v[0..4].parse::<i32>().ok()?, digits(&v[4..6])?, digits(&v[6..8])?);
    if v.len() >= 15 && v.as_bytes()[8] == b'T' {
        let (h, mi, s) = (digits(&v[9..11])?, digits(&v[11..13])?, digits(&v[13..15])?);
        let utc = v.ends_with('Z');
        return Some((Civil { y, m, d, h, mi, s }, true, utc));
    }
    Some((Civil::date(y, m, d), false, false))
}

fn parse_time(params: &[(String, String)], value: &str) -> Option<RawTime> {
    let (civil, has_time, utc) = parse_civil(value)?;
    let all_day = !has_time || param(params, "VALUE") == Some("DATE");
    let zone = if all_day {
        Zone::Floating
    } else if utc {
        Zone::Utc
    } else if let Some(tz) = param(params, "TZID") {
        Zone::Named(tz.to_string())
    } else {
        Zone::Floating
    };
    Some(RawTime { civil, zone, all_day })
}

/// `P1D`, `PT1H30M`, `P2W` as seconds.
fn parse_duration(value: &str) -> Option<i64> {
    let v = value.trim();
    let (negative, v) = match v.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let mut total = 0i64;
    let mut number = String::new();
    let mut in_time = false;
    for c in v.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => number.push(c),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                total += n * match (unit, in_time) {
                    ('W', _) => 604_800,
                    ('D', _) => 86_400,
                    ('H', true) => 3600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
        }
    }
    Some(if negative { -total } else { total })
}

fn weekday_code(code: &str) -> Option<u32> {
    Some(match code {
        "SU" => 0,
        "MO" => 1,
        "TU" => 2,
        "WE" => 3,
        "TH" => 4,
        "FR" => 5,
        "SA" => 6,
        _ => return None,
    })
}

fn parse_rule(value: &str) -> Option<Rule> {
    let mut rule = Rule { freq: Freq::Daily, interval: 1, count: None, until: None, by_day: Vec::new(), by_month_day: Vec::new() };
    let mut have_freq = false;
    for part in value.split(';') {
        let (k, v) = part.split_once('=')?;
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => {
                rule.freq = match v.to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    _ => return None,
                };
                have_freq = true;
            }
            "INTERVAL" => rule.interval = v.parse::<u32>().ok()?.max(1),
            "COUNT" => rule.count = v.parse().ok(),
            "UNTIL" => rule.until = parse_civil(v).map(|(c, has_time, _)| (c, !has_time)),
            "BYDAY" => {
                for item in v.split(',') {
                    let item = item.trim();
                    if item.len() < 2 {
                        continue;
                    }
                    let (num, code) = item.split_at(item.len() - 2);
                    let ord = if num.is_empty() { 0 } else { num.parse::<i32>().ok()? };
                    rule.by_day.push((ord, weekday_code(&code.to_ascii_uppercase())?));
                }
            }
            "BYMONTHDAY" => rule.by_month_day = v.split(',').filter_map(|d| d.trim().parse().ok()).collect(),
            _ => {}
        }
    }
    have_freq.then_some(rule)
}

/// Reads an `.ics` document. Cancelled events are left out; an event that replaces one occurrence of a
/// repeating event (`RECURRENCE-ID`) removes that occurrence from the series.
pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    let mut current: Option<RawEvent> = None;
    let mut duration: Option<i64> = None;
    let mut end_seen = false;
    let mut cancelled = false;

    for line in unfold(text) {
        let Some((name, params, value)) = split_property(&line) else {
            let trimmed = line.trim().to_ascii_uppercase();
            if trimmed == "END:VEVENT" {
                // Handled below (it has a ':' so it normally parses); kept for odd inputs.
            }
            continue;
        };
        match (name.as_str(), current.as_mut()) {
            ("X-WR-CALNAME", None) => parsed.name = Some(unescape(&value)).filter(|n| !n.trim().is_empty()),
            ("BEGIN", _) if value.eq_ignore_ascii_case("VEVENT") => {
                let blank = RawTime { civil: Civil::date(1970, 1, 1), zone: Zone::Floating, all_day: false };
                current = Some(RawEvent {
                    uid: String::new(),
                    summary: String::new(),
                    location: String::new(),
                    start: blank.clone(),
                    end: blank,
                    rule: None,
                    exdates: Vec::new(),
                    recurrence_id: None,
                });
                duration = None;
                end_seen = false;
                cancelled = false;
            }
            ("END", Some(_)) if value.eq_ignore_ascii_case("VEVENT") => {
                let mut ev = current.take().unwrap();
                if !end_seen {
                    let secs = duration.unwrap_or(if ev.start.all_day { 86_400 } else { 0 });
                    ev.end = RawTime { civil: Civil::from_secs(ev.start.civil.secs() + secs), ..ev.start.clone() };
                }
                if !cancelled && ev.start.civil.y >= 1900 {
                    parsed.events.push(ev);
                }
            }
            ("UID", Some(ev)) => ev.uid = value,
            ("SUMMARY", Some(ev)) => ev.summary = unescape(&value),
            ("LOCATION", Some(ev)) => ev.location = unescape(&value),
            ("STATUS", Some(_)) => cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            ("DTSTART", Some(ev)) => {
                if let Some(t) = parse_time(&params, &value) {
                    ev.start = t;
                }
            }
            ("DTEND", Some(ev)) => {
                if let Some(t) = parse_time(&params, &value) {
                    ev.end = t;
                    end_seen = true;
                }
            }
            ("DURATION", Some(_)) => duration = parse_duration(&value),
            ("RRULE", Some(ev)) => ev.rule = parse_rule(&value),
            ("EXDATE", Some(ev)) => {
                for item in value.split(',') {
                    if let Some((c, _, _)) = parse_civil(item) {
                        ev.exdates.push(c);
                    }
                }
            }
            ("RECURRENCE-ID", Some(ev)) => ev.recurrence_id = parse_civil(&value).map(|(c, _, _)| c),
            _ => {}
        }
    }

    // Replace-one-occurrence events: drop that occurrence from the series.
    let overrides: Vec<(String, Civil)> = parsed.events.iter().filter_map(|e| e.recurrence_id.map(|r| (e.uid.clone(), r))).collect();
    for ev in parsed.events.iter_mut().filter(|e| e.recurrence_id.is_none()) {
        for (uid, at) in &overrides {
            if *uid == ev.uid {
                ev.exdates.push(*at);
            }
        }
    }
    parsed
}

// ---- expansion -------------------------------------------------------------------------------

/// One occurrence of an event, in the civil time of the zone it was written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub start: Civil,
    pub end: Civil,
}

const MAX_OCCURRENCES: usize = 600;
const MAX_STEPS: u32 = 20_000;

fn nth_weekday(y: i32, m: u32, ord: i32, wd: u32) -> Option<u32> {
    let first = Civil::date(y, m, 1).weekday();
    let dim = days_in_month(y, m) as i32;
    if ord > 0 {
        let day = 1 + ((wd + 7 - first) % 7) as i32 + (ord - 1) * 7;
        (day <= dim).then_some(day as u32)
    } else if ord < 0 {
        let last_wd = Civil::date(y, m, dim as u32).weekday();
        let day = dim - ((last_wd + 7 - wd) % 7) as i32 + (ord + 1) * 7;
        (day >= 1).then_some(day as u32)
    } else {
        None
    }
}

/// The occurrences of `ev` that overlap the days `from_day..to_day` (days since 1970-01-01).
pub fn occurrences(ev: &RawEvent, from_day: i64, to_day: i64) -> Vec<Occurrence> {
    let (from, to) = (from_day * 86_400, to_day * 86_400);
    let length = (ev.end.civil.secs() - ev.start.civil.secs()).max(0);
    let overlaps = |start: i64| start < to && (start + length > from || (length == 0 && start >= from));

    let Some(rule) = &ev.rule else {
        let start = ev.start.civil.secs();
        return if overlaps(start) { vec![Occurrence { start: ev.start.civil, end: ev.end.civil }] } else { Vec::new() };
    };

    let excluded = |c: &Civil| ev.exdates.iter().any(|x| if ev.start.all_day { x.days() == c.days() } else { x == c });
    let until = rule.until.map(|(u, date_only)| if date_only { u.secs() + 86_399 } else { u.secs() });
    let base = ev.start.civil;

    // Candidate starts, in order.
    let mut out = Vec::new();
    let mut produced = 0u32;
    let mut consider = |start: Civil, out: &mut Vec<Occurrence>, produced: &mut u32| -> bool {
        let secs = start.secs();
        if secs < base.secs() {
            return true;
        }
        if until.is_some_and(|u| secs > u) || rule.count.is_some_and(|c| *produced >= c) || secs >= to {
            return false;
        }
        *produced += 1;
        if overlaps(secs) && !excluded(&start) {
            out.push(Occurrence { start, end: Civil::from_secs(secs + length) });
        }
        out.len() < MAX_OCCURRENCES
    };

    match rule.freq {
        Freq::Daily => {
            for k in 0..MAX_STEPS {
                let start = Civil::from_secs(base.secs() + k as i64 * rule.interval as i64 * 86_400);
                if !consider(start, &mut out, &mut produced) {
                    break;
                }
            }
        }
        Freq::Weekly => {
            let days: Vec<u32> = if rule.by_day.is_empty() { vec![base.weekday()] } else { rule.by_day.iter().map(|(_, w)| *w).collect() };
            let week0 = base.days() - ((base.weekday() + 6) % 7) as i64; // Monday of the first week
            'weeks: for k in 0..MAX_STEPS {
                let monday = week0 + k as i64 * rule.interval as i64 * 7;
                let mut week_days: Vec<u32> = days.clone();
                week_days.sort_by_key(|w| (w + 6) % 7);
                for wd in week_days {
                    let day = monday + ((wd + 6) % 7) as i64;
                    let (y, m, d) = civil_from_days(day);
                    if !consider(base.with_date(y, m, d), &mut out, &mut produced) {
                        break 'weeks;
                    }
                }
            }
        }
        Freq::Monthly => {
            for k in 0..MAX_STEPS {
                let months = base.m as i64 - 1 + k as i64 * rule.interval as i64;
                let (y, m) = (base.y + months.div_euclid(12) as i32, (months.rem_euclid(12) + 1) as u32);
                let mut days: Vec<u32> = if !rule.by_day.is_empty() {
                    rule.by_day.iter().filter_map(|(ord, wd)| nth_weekday(y, m, *ord, *wd)).collect()
                } else if !rule.by_month_day.is_empty() {
                    rule.by_month_day.iter().copied().filter(|d| *d >= 1 && *d <= days_in_month(y, m)).collect()
                } else if base.d <= days_in_month(y, m) {
                    vec![base.d]
                } else {
                    Vec::new()
                };
                days.sort_unstable();
                for d in days {
                    if !consider(base.with_date(y, m, d), &mut out, &mut produced) {
                        return out;
                    }
                }
                if Civil::date(y, m, 1).secs() >= to {
                    break;
                }
            }
        }
        Freq::Yearly => {
            for k in 0..MAX_STEPS.min(500) {
                let y = base.y + (k * rule.interval) as i32;
                if base.d > days_in_month(y, base.m) {
                    continue;
                }
                if !consider(base.with_date(y, base.m, base.d), &mut out, &mut produced) {
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> i64 {
        days_from_civil(y, m, d)
    }

    fn one(text: &str) -> RawEvent {
        parse(text).events.remove(0)
    }

    fn wrap(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nX-WR-CALNAME:Work\r\nBEGIN:VEVENT\r\nUID:a@x\r\n{body}END:VEVENT\r\nEND:VCALENDAR\r\n")
    }

    #[test]
    fn civil_arithmetic() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(Civil::date(2026, 12, 22).weekday(), 2, "22 Dec 2026 is a Tuesday");
        assert_eq!(Civil::date(2026, 1, 3).weekday(), 6);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        let c = Civil { y: 2026, m: 12, d: 31, h: 23, mi: 30, s: 0 };
        assert_eq!(Civil::from_secs(c.secs() + 3600), Civil { y: 2027, m: 1, d: 1, h: 0, mi: 30, s: 0 });
    }

    #[test]
    fn parses_calendar_name_and_an_all_day_event() {
        let p = parse(&wrap("SUMMARY:Bindhushree bday\r\nDTSTART;VALUE=DATE:20260103\r\nDTEND;VALUE=DATE:20260104\r\n"));
        assert_eq!(p.name.as_deref(), Some("Work"));
        let e = &p.events[0];
        assert_eq!(e.summary, "Bindhushree bday");
        assert!(e.start.all_day);
        assert_eq!(e.start.civil, Civil::date(2026, 1, 3));
        assert_eq!(e.end.civil, Civil::date(2026, 1, 4));
    }

    #[test]
    fn all_day_event_without_end_lasts_one_day() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART;VALUE=DATE:20260103\r\n"));
        assert_eq!(e.end.civil, Civil::date(2026, 1, 4));
    }

    #[test]
    fn utc_and_named_zones_and_duration() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260103T100000Z\r\nDURATION:PT1H30M\r\n"));
        assert_eq!(e.start.zone, Zone::Utc);
        assert_eq!(e.end.civil, Civil { y: 2026, m: 1, d: 3, h: 11, mi: 30, s: 0 });
        let e = one(&wrap("SUMMARY:x\r\nDTSTART;TZID=Asia/Kolkata:20260103T090000\r\nDTEND;TZID=Asia/Kolkata:20260103T100000\r\n"));
        assert_eq!(e.start.zone, Zone::Named("Asia/Kolkata".into()));
    }

    #[test]
    fn unfolds_lines_and_unescapes_text() {
        let e = one(&wrap("SUMMARY:Lunch\\, with\r\n  Sam\\nHome\r\nDTSTART:20260103T120000\r\n"));
        assert_eq!(e.summary, "Lunch, with Sam\nHome");
    }

    #[test]
    fn cancelled_events_are_skipped() {
        assert!(parse(&wrap("SUMMARY:x\r\nSTATUS:CANCELLED\r\nDTSTART:20260103T120000\r\n")).events.is_empty());
    }

    #[test]
    fn a_plain_event_is_found_only_in_its_window() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260103T100000\r\nDTEND:20260103T110000\r\n"));
        assert_eq!(occurrences(&e, day(2026, 1, 1), day(2026, 1, 10)).len(), 1);
        assert!(occurrences(&e, day(2026, 1, 4), day(2026, 1, 10)).is_empty());
        assert!(occurrences(&e, day(2025, 12, 1), day(2026, 1, 3)).is_empty());
    }

    #[test]
    fn a_multi_day_event_overlaps_every_day_it_spans() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART;VALUE=DATE:20260105\r\nDTEND;VALUE=DATE:20260108\r\n"));
        assert_eq!(occurrences(&e, day(2026, 1, 7), day(2026, 1, 8)).len(), 1);
        assert!(occurrences(&e, day(2026, 1, 8), day(2026, 1, 9)).is_empty(), "the end date is exclusive");
    }

    #[test]
    fn weekly_by_day_with_count() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260105T100000\r\nDTEND:20260105T110000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4\r\n"));
        let o = occurrences(&e, day(2026, 1, 1), day(2026, 3, 1));
        let days: Vec<(u32, u32)> = o.iter().map(|x| (x.start.m, x.start.d)).collect();
        assert_eq!(days, vec![(1, 5), (1, 7), (1, 12), (1, 14)]);
    }

    #[test]
    fn daily_interval_until_and_exdate() {
        // A timed UNTIL at midnight ends before that day's 08:00 start.
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260101T080000\r\nRRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20260109T000000Z\r\nEXDATE:20260105T080000\r\n"));
        let days: Vec<u32> = occurrences(&e, day(2026, 1, 1), day(2026, 2, 1)).iter().map(|x| x.start.d).collect();
        assert_eq!(days, vec![1, 3, 7]);
    }

    #[test]
    fn a_date_only_until_includes_that_whole_day() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260101T080000\r\nRRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20260109\r\n"));
        let days: Vec<u32> = occurrences(&e, day(2026, 1, 1), day(2026, 2, 1)).iter().map(|x| x.start.d).collect();
        assert_eq!(days, vec![1, 3, 5, 7, 9]);
    }

    #[test]
    fn monthly_on_the_first_monday_and_the_last_friday() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260105T100000\r\nRRULE:FREQ=MONTHLY;BYDAY=1MO\r\n"));
        let days: Vec<(u32, u32)> = occurrences(&e, day(2026, 1, 1), day(2026, 4, 1)).iter().map(|x| (x.start.m, x.start.d)).collect();
        assert_eq!(days, vec![(1, 5), (2, 2), (3, 2)]);
        let e = one(&wrap("SUMMARY:x\r\nDTSTART:20260130T100000\r\nRRULE:FREQ=MONTHLY;BYDAY=-1FR\r\n"));
        let days: Vec<(u32, u32)> = occurrences(&e, day(2026, 1, 1), day(2026, 4, 1)).iter().map(|x| (x.start.m, x.start.d)).collect();
        assert_eq!(days, vec![(1, 30), (2, 27), (3, 27)]);
    }

    #[test]
    fn yearly_birthday_skips_missing_leap_days() {
        let e = one(&wrap("SUMMARY:x\r\nDTSTART;VALUE=DATE:20240229\r\nRRULE:FREQ=YEARLY\r\n"));
        let years: Vec<i32> = occurrences(&e, day(2024, 1, 1), day(2029, 1, 1)).iter().map(|x| x.start.y).collect();
        assert_eq!(years, vec![2024, 2028]);
    }

    #[test]
    fn a_replaced_occurrence_removes_the_original() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nSUMMARY:Standup\r\nDTSTART:20260105T090000\r\nRRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20260106T090000\r\nSUMMARY:Standup (moved)\r\nDTSTART:20260106T150000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let p = parse(text);
        let mut all: Vec<(String, u32, u32)> = Vec::new();
        for ev in &p.events {
            for o in occurrences(ev, day(2026, 1, 1), day(2026, 2, 1)) {
                all.push((ev.summary.clone(), o.start.d, o.start.h));
            }
        }
        all.sort();
        assert_eq!(all, vec![("Standup".into(), 5, 9), ("Standup".into(), 7, 9), ("Standup (moved)".into(), 6, 15)]);
    }

    #[test]
    fn garbage_is_ignored() {
        assert!(parse("hello\r\nnot a calendar").events.is_empty());
        assert!(parse("").events.is_empty());
    }
}
