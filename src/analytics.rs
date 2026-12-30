use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{params, Connection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeKind {
    Day,
    Week,
    Month,
}

impl RangeKind {
    pub fn label(&self) -> &'static str {
        match self {
            RangeKind::Day => "day",
            RangeKind::Week => "week",
            RangeKind::Month => "month",
        }
    }
    /// [start, end) for the period containing `ref_date`.
    pub fn bounds(&self, ref_date: NaiveDate) -> (String, String) {
        let (start, end) = match self {
            RangeKind::Day => (ref_date, ref_date + Duration::days(1)),
            RangeKind::Week => {
                // Mon-Sun week
                let dow = ref_date.weekday().num_days_from_monday() as i64;
                let mon = ref_date - Duration::days(dow);
                (mon, mon + Duration::days(7))
            }
            RangeKind::Month => {
                let first = NaiveDate::from_ymd_opt(ref_date.year(), ref_date.month(), 1).unwrap();
                let (ny, nm) = if ref_date.month() == 12 {
                    (ref_date.year() + 1, 1)
                } else {
                    (ref_date.year(), ref_date.month() + 1)
                };
                (first, NaiveDate::from_ymd_opt(ny, nm, 1).unwrap())
            }
        };
        let fmt = |d: NaiveDate| {
            NaiveDateTime::new(d, NaiveTime::default())
                .format("%Y-%m-%dT%H:%M:%S")
                .to_string()
        };
        (fmt(start), fmt(end))
    }
    /// Move the reference date by one period (dir = +1 / -1).
    pub fn shift(&self, ref_date: NaiveDate, dir: i64) -> NaiveDate {
        match self {
            RangeKind::Day => ref_date + Duration::days(dir),
            RangeKind::Week => ref_date + Duration::days(7 * dir),
            RangeKind::Month => {
                let total = ref_date.year() * 12 + (ref_date.month() as i32 - 1) + dir as i32;
                let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
                NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(ref_date)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppUsage {
    pub exe_name: String,
    pub exe_path: String,
    pub category: String,
    pub seconds: i64,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub total_secs: i64,
    pub distinct_apps: i64,
    pub longest_secs: i64,
    pub top_apps: Vec<AppUsage>,
    pub by_hour: [i64; 24],
}

pub fn query(conn: &Connection, kind: RangeKind, ref_date: NaiveDate) -> Result<Summary> {
    let (from, to) = kind.bounds(ref_date);
    let mut sum = Summary {
        total_secs: conn.query_row(
            "SELECT COALESCE(SUM(seconds),0) FROM sessions WHERE started_at >= ?1 AND started_at < ?2",
            params![from, to],
            |r| r.get(0),
        )?,
        distinct_apps: conn.query_row(
            "SELECT COUNT(DISTINCT app_id) FROM sessions WHERE started_at >= ?1 AND started_at < ?2",
            params![from, to],
            |r| r.get(0),
        )?,
        longest_secs: conn.query_row(
            "SELECT COALESCE(MAX(seconds),0) FROM sessions WHERE started_at >= ?1 AND started_at < ?2",
            params![from, to],
            |r| r.get(0),
        )?,
        ..Default::default()
    };

    let mut stmt = conn.prepare(
        "SELECT a.exe_name, a.exe_path, a.category, SUM(s.seconds) FROM sessions s
         JOIN apps a ON a.id = s.app_id
         WHERE s.started_at >= ?1 AND s.started_at < ?2
         GROUP BY s.app_id ORDER BY SUM(s.seconds) DESC LIMIT 50",
    )?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok(AppUsage {
            exe_name: r.get(0)?,
            exe_path: r.get(1)?,
            category: r.get(2)?,
            seconds: r.get(3)?,
        })
    })?;
    for r in rows {
        sum.top_apps.push(r?);
    }
    drop(stmt);

    // shortcut: a session spanning an hour boundary counts toward its start hour.
    let mut stmt = conn.prepare(
        "SELECT CAST(strftime('%H', started_at) AS INTEGER), SUM(seconds) FROM sessions
         WHERE started_at >= ?1 AND started_at < ?2 GROUP BY 1",
    )?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok::<(usize, i64), rusqlite::Error>((r.get(0)?, r.get(1)?))
    })?;
    for r in rows {
        let (h, secs) = r?;
        if h < 24 {
            sum.by_hour[h] = secs;
        }
    }
    Ok(sum)
}

fn sum_between(conn: &Connection, from: NaiveDateTime, to: NaiveDateTime) -> Result<i64> {
    let f = from.format("%Y-%m-%dT%H:%M:%S").to_string();
    let t = to.format("%Y-%m-%dT%H:%M:%S").to_string();
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(seconds),0) FROM sessions WHERE started_at >= ?1 AND started_at < ?2",
        params![f, t],
        |r| r.get(0),
    )?)
}

fn sum_between_app(conn: &Connection, from: NaiveDateTime, to: NaiveDateTime, exe_path: &str) -> Result<i64> {
    let f = from.format("%Y-%m-%dT%H:%M:%S").to_string();
    let t = to.format("%Y-%m-%dT%H:%M:%S").to_string();
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(s.seconds),0) FROM sessions s
         JOIN apps a ON a.id = s.app_id
         WHERE s.started_at >= ?1 AND s.started_at < ?2 AND a.exe_path = ?3",
        params![f, t, exe_path],
        |r| r.get(0),
    )?)
}

/// Per-bucket totals for the chart/trend panels: Day->24 hours, Week->Mon..Sun, Month->each day.
pub fn bucket_totals(
    conn: &Connection,
    kind: RangeKind,
    ref_date: NaiveDate,
) -> Result<Vec<(String, i64)>> {
    bucket_totals_inner(conn, kind, ref_date, None)
}

pub fn app_bucket_totals(
    conn: &Connection,
    kind: RangeKind,
    ref_date: NaiveDate,
    exe_path: &str,
) -> Result<Vec<(String, i64)>> {
    bucket_totals_inner(conn, kind, ref_date, Some(exe_path))
}

fn bucket_totals_inner(
    conn: &Connection,
    kind: RangeKind,
    ref_date: NaiveDate,
    exe_path: Option<&str>,
) -> Result<Vec<(String, i64)>> {
    let mut out = Vec::new();
    let at =
        |d: NaiveDate, h: u32| NaiveDateTime::new(d, NaiveTime::from_hms_opt(h, 0, 0).unwrap());
    let sum = |from: NaiveDateTime, to: NaiveDateTime| -> Result<i64> {
        match exe_path {
            Some(p) => sum_between_app(conn, from, to, p),
            None => sum_between(conn, from, to),
        }
    };
    match kind {
        RangeKind::Day => {
            for h in 0..24u32 {
                let s = sum(at(ref_date, h), at(ref_date, h) + Duration::hours(1))?;
                out.push((format!("{h}"), s));
            }
        }
        RangeKind::Week => {
            let dow = ref_date.weekday().num_days_from_monday() as i64;
            let mon = ref_date - Duration::days(dow);
            for i in 0..7i64 {
                let d = mon + Duration::days(i);
                let s = sum(at(d, 0), at(d, 0) + Duration::days(1))?;
                out.push((d.format("%a").to_string(), s));
            }
        }
        RangeKind::Month => {
            let first = NaiveDate::from_ymd_opt(ref_date.year(), ref_date.month(), 1).unwrap();
            let mut d = first;
            while d.month() == first.month() {
                let s = sum(at(d, 0), at(d, 0) + Duration::days(1))?;
                out.push((d.format("%d").to_string(), s));
                d += Duration::days(1);
            }
        }
    }
    Ok(out)
}

pub fn fmt_dur(secs: i64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    match (h, m, secs % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, 0) => format!("{m}m"),
        (0, m, s) => format!("{m}m {s:02}s"),
        (h, 0, _) => format!("{h}h"),
        (h, m, _) => format!("{h}h {m:02}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn week_is_monday_sunday() {
        // 2026-12-14 is a Monday; 2026-12-20 Sunday -- same week.
        let (a, _) = RangeKind::Week.bounds(d(2026, 12, 14));
        let (b, _) = RangeKind::Week.bounds(d(2026, 12, 20));
        assert_eq!(a, b);
        assert!(a.starts_with("2026-12-14"));
        // next Monday starts a new week
        let (c, _) = RangeKind::Week.bounds(d(2026, 12, 21));
        assert!(c.starts_with("2026-12-21"));
    }

    #[test]
    fn month_dec_rolls_to_january() {
        let (_, end) = RangeKind::Month.bounds(d(2026, 12, 14));
        assert!(end.starts_with("2027-01-01"), "got {end}");
    }

    #[test]
    fn month_shift_jan_minus_one_is_prev_dec() {
        assert_eq!(RangeKind::Month.shift(d(2027, 1, 15), -1), d(2026, 12, 1));
    }
}
