use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};

use crate::models::{Effort, Priority};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Priority,
    Project,
    Estimate,
    DueDate,
    Effort,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedToken {
    pub kind: TokenKind,
    pub label: String,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedQuickAdd {
    pub title: String,
    pub priority: Option<Priority>,
    pub project_name: Option<String>,
    pub estimate_min: Option<u32>,
    pub effort: Option<Effort>,
    pub due_at: Option<DateTime<Utc>>,
    pub tokens: Vec<ParsedToken>,
}

/// Parse quick-add text inline.
/// Supports:
/// - `!1`..`!4` priority
/// - `#project` project tag
/// - `~30m`, `~1h`, `~1h30m` estimate
/// - `@s`, `@m`, `@l` effort
/// - `today`, `tomorrow`, `tom`, `mon`..`sun`, `in 3d`, `in 2w`, `YYYY-MM-DD`, `3pm`, `9:30am`, `14:30`
pub fn parse_quick_add(input: &str, now: DateTime<Utc>) -> ParsedQuickAdd {
    let words: Vec<&str> = input.split_whitespace().collect();
    let mut title_parts: Vec<&str> = Vec::new();
    let mut tokens: Vec<ParsedToken> = Vec::new();

    let mut priority: Option<Priority> = None;
    let mut project_name: Option<String> = None;
    let mut estimate_min: Option<u32> = None;
    let mut effort: Option<Effort> = None;
    let mut due_date: Option<NaiveDate> = None;
    let mut due_time: Option<NaiveTime> = None;

    let today = now.date_naive();
    let mut i = 0;

    while i < words.len() {
        let w = words[i];
        let lower = w.to_ascii_lowercase();

        // Priority: !1..4
        if priority.is_none() && matches!(lower.as_str(), "!1" | "!2" | "!3" | "!4") {
            let p = match lower.as_str() {
                "!1" => Priority::P1,
                "!2" => Priority::P2,
                "!3" => Priority::P3,
                _ => Priority::P4,
            };
            priority = Some(p);
            tokens.push(ParsedToken {
                kind: TokenKind::Priority,
                label: p.label().to_string(),
                raw: w.to_string(),
            });
            i += 1;
            continue;
        }

        // Effort: @s, @m, @l
        if effort.is_none() && matches!(lower.as_str(), "@s" | "@m" | "@l") {
            let e = Effort::from_str_code(&lower[1..]);
            effort = Some(e);
            tokens.push(ParsedToken {
                kind: TokenKind::Effort,
                label: format!("Effort {}", e.as_str()),
                raw: w.to_string(),
            });
            i += 1;
            continue;
        }

        // Project: #name
        if project_name.is_none() && w.starts_with('#') && w.len() > 1 {
            let name = w[1..].to_string();
            project_name = Some(name.clone());
            tokens.push(ParsedToken {
                kind: TokenKind::Project,
                label: format!("#{name}"),
                raw: w.to_string(),
            });
            i += 1;
            continue;
        }

        // Estimate: ~30m, ~1h, ~1h30m
        if estimate_min.is_none() && lower.starts_with('~') && lower.len() > 1 {
            if let Some(mins) = parse_estimate(&lower[1..]) {
                estimate_min = Some(mins);
                tokens.push(ParsedToken {
                    kind: TokenKind::Estimate,
                    label: format_estimate(mins),
                    raw: w.to_string(),
                });
                i += 1;
                continue;
            }
        }

        // Relative date: "in 3d" / "in 2w"
        if due_date.is_none() && lower == "in" && i + 1 < words.len() {
            if let Some(days) = parse_relative_days(&words[i + 1].to_ascii_lowercase()) {
                let d = today + Duration::days(days);
                due_date = Some(d);
                tokens.push(ParsedToken {
                    kind: TokenKind::DueDate,
                    label: d.format("%b %d").to_string(),
                    raw: format!("{} {}", w, words[i + 1]),
                });
                i += 2;
                continue;
            }
        }

        // Named dates: today, tomorrow, weekdays, YYYY-MM-DD
        if due_date.is_none() {
            if let Some((d, label)) = parse_date_word(&lower, today) {
                due_date = Some(d);
                tokens.push(ParsedToken {
                    kind: TokenKind::DueDate,
                    label,
                    raw: w.to_string(),
                });
                i += 1;
                continue;
            }
        }

        // Time of day: 3pm, 9:30am, 14:30
        if due_time.is_none() {
            if let Some(t) = parse_time_word(&lower) {
                due_time = Some(t);
                tokens.push(ParsedToken {
                    kind: TokenKind::DueDate,
                    label: t.format("%H:%M").to_string(),
                    raw: w.to_string(),
                });
                i += 1;
                continue;
            }
        }

        title_parts.push(w);
        i += 1;
    }

    let due_at = match (due_date, due_time) {
        (Some(d), Some(t)) => Some(Utc.from_utc_datetime(&d.and_time(t))),
        (Some(d), None) => {
            let t = NaiveTime::from_hms_opt(18, 0, 0).unwrap();
            Some(Utc.from_utc_datetime(&d.and_time(t)))
        }
        (None, Some(t)) => Some(Utc.from_utc_datetime(&today.and_time(t))),
        (None, None) => None,
    };

    ParsedQuickAdd {
        title: title_parts.join(" "),
        priority,
        project_name,
        estimate_min,
        effort,
        due_at,
        tokens,
    }
}

fn parse_estimate(s: &str) -> Option<u32> {
    if let Some(h_idx) = s.find('h') {
        let hours: u32 = s[..h_idx].parse().ok()?;
        let rest = &s[h_idx + 1..];
        let mins: u32 = if rest.is_empty() {
            0
        } else {
            let m_str = rest.strip_suffix('m')?;
            m_str.parse().ok()?
        };
        let total = hours * 60 + mins;
        return (total > 0).then_some(total);
    }
    if let Some(m_str) = s.strip_suffix('m') {
        let mins: u32 = m_str.parse().ok()?;
        return (mins > 0).then_some(mins);
    }
    None
}

fn format_estimate(mins: u32) -> String {
    if mins >= 60 {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("~{h}h")
        } else {
            format!("~{h}h{m}m")
        }
    } else {
        format!("~{mins}m")
    }
}

fn parse_relative_days(s: &str) -> Option<i64> {
    if let Some(n) = s.strip_suffix('d') {
        let days: i64 = n.parse().ok()?;
        return (days >= 0).then_some(days);
    }
    if let Some(n) = s.strip_suffix('w') {
        let weeks: i64 = n.parse().ok()?;
        return (weeks >= 0).then_some(weeks * 7);
    }
    None
}

fn parse_date_word(lower: &str, today: NaiveDate) -> Option<(NaiveDate, String)> {
    match lower {
        "today" | "tod" => return Some((today, "Today".to_string())),
        "tomorrow" | "tom" => return Some((today + Duration::days(1), "Tomorrow".to_string())),
        _ => {}
    }

    let target_wd = match lower {
        "mon" | "monday" => Some(Weekday::Mon),
        "tue" | "tues" | "tuesday" => Some(Weekday::Tue),
        "wed" | "wednesday" => Some(Weekday::Wed),
        "thu" | "thur" | "thursday" => Some(Weekday::Thu),
        "fri" | "friday" => Some(Weekday::Fri),
        "sat" | "saturday" => Some(Weekday::Sat),
        "sun" | "sunday" => Some(Weekday::Sun),
        _ => None,
    };

    if let Some(wd) = target_wd {
        let cur = today.weekday().num_days_from_monday() as i64;
        let tgt = wd.num_days_from_monday() as i64;
        let mut diff = tgt - cur;
        if diff <= 0 {
            diff += 7;
        }
        let d = today + Duration::days(diff);
        return Some((d, d.format("%a %b %d").to_string()));
    }

    if lower.len() == 10 {
        if let Ok(d) = NaiveDate::parse_from_str(lower, "%Y-%m-%d") {
            return Some((d, d.format("%b %d").to_string()));
        }
    }

    None
}

fn parse_time_word(lower: &str) -> Option<NaiveTime> {
    if let Some(rest) = lower
        .strip_suffix("am")
        .or_else(|| lower.strip_suffix("pm"))
    {
        let is_pm = lower.ends_with("pm");
        let (h_str, m_str) = match rest.split_once(':') {
            Some((h, m)) => (h, m),
            None => (rest, "0"),
        };
        let mut h: u32 = h_str.parse().ok()?;
        let m: u32 = m_str.parse().ok()?;
        if h == 0 || h > 12 || m >= 60 {
            return None;
        }
        if is_pm && h != 12 {
            h += 12;
        } else if !is_pm && h == 12 {
            h = 0;
        }
        return NaiveTime::from_hms_opt(h, m, 0);
    }

    if let Some((h_str, m_str)) = lower.split_once(':') {
        if h_str.len() <= 2 && m_str.len() == 2 {
            let h: u32 = h_str.parse().ok()?;
            let m: u32 = m_str.parse().ok()?;
            return NaiveTime::from_hms_opt(h, m, 0);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_inline_tokens() {
        let now = DateTime::parse_from_rfc3339("2026-06-15T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc); // Monday
        let parsed = parse_quick_add("Write release notes !1 #launch ~45m tomorrow 3pm", now);
        assert_eq!(parsed.title, "Write release notes");
        assert_eq!(parsed.priority, Some(Priority::P1));
        assert_eq!(parsed.project_name.as_deref(), Some("launch"));
        assert_eq!(parsed.estimate_min, Some(45));
        assert_eq!(
            parsed.due_at,
            Some(
                DateTime::parse_from_rfc3339("2026-06-16T15:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        assert_eq!(parsed.tokens.len(), 5);
    }

    #[test]
    fn parses_relative_and_weekday_dates() {
        let now = DateTime::parse_from_rfc3339("2026-06-15T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc); // Monday
        let r1 = parse_quick_add("Follow up in 3d", now);
        assert_eq!(r1.title, "Follow up");
        assert_eq!(r1.due_at.unwrap().date_naive().to_string(), "2026-06-18");

        let r2 = parse_quick_add("Design review wed ~1h30m", now);
        assert_eq!(r2.title, "Design review");
        assert_eq!(r2.estimate_min, Some(90));
        assert_eq!(r2.due_at.unwrap().date_naive().to_string(), "2026-06-17");
    }
}
