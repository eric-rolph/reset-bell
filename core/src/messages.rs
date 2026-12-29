//! What the notifications say.

use crate::feeds::shorten;
use crate::model::{Event, Kind, Provider, State};
use chrono::{DateTime, Local, Utc};

/// Fits the four lines that Windows shows, where longer text is cut off in the middle of a word. Apple's
/// banners have four lines in all, and the last one is the footer.
const MAX_BODY_CHARS: usize = if cfg!(target_vendor = "apple") { 110 } else { 150 };
const MAX_LINES: usize = 4;
const LINES_BEFORE_FOOTER: usize = if cfg!(target_vendor = "apple") { 3 } else { 4 };
/// About what fits next to the icon.
const LINE_CHARS: usize = 45;

const FOR_DETAILS: &str = if cfg!(any(target_os = "ios", target_os = "android")) {
    "Open the app for details"
} else {
    "Open the bell's menu for details"
};

/// A notification. Clicking it opens `url`, or the app when there is none.
pub struct Toast {
    pub title: String,
    pub body: String,
    pub footer: String,
    pub url: Option<String>,
    /// A notification replaces an earlier one with the same tag.
    pub tag: &'static str,
    pub silent: bool,
}

pub fn local_time(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%b %-d, %-I:%M %p").to_string()
}

pub fn day(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%b %-d").to_string()
}

/// One notification for everything a check turned up, however much that is.
pub fn news(events: &[Event], now: DateTime<Utc>) -> Option<Toast> {
    match events {
        [] => None,
        [event] => Some(one(event, now)),
        several => {
            let mut lines: Vec<String> = Vec::new();
            let mut room = LINES_BEFORE_FOOTER;
            let shown = several.len().min(MAX_LINES);
            for (event, others) in several.iter().rev().zip((0..shown).rev()) {
                let what = event.headline();
                // Every line without plans fits in one row then.
                let what = what.strip_suffix(" available").unwrap_or(&what);
                let when = day(event.date);
                let mut line = format!("{what} ({when})");
                room = room.saturating_sub(1);
                // The plans too, if every other reset still gets its line.
                if let Some(scope) = &event.scope {
                    let full = format!("{what} ({when}, for {scope})");
                    let more = full.chars().count().div_ceil(LINE_CHARS) - 1;
                    if more + others <= room {
                        room -= more;
                        line = full;
                    }
                }
                lines.push(line);
            }
            let what =
                if several.iter().all(Event::landed) { "new resets" } else { "reset updates" };
            Some(Toast {
                title: format!("{} {what}", several.len()),
                body: lines.join("\n"),
                footer: FOR_DETAILS.into(),
                url: None,
                tag: "news",
                silent: true,
            })
        }
    }
}

pub fn one(event: &Event, now: DateTime<Utc>) -> Toast {
    let mut body = String::new();
    if let Some(scope) = &event.scope {
        body += &format!("For {scope}. ");
    }
    if let Some(until) = event.open_deadline(now) {
        let use_it = if event.some_plans() { "Some plans can use it until" } else { "Use it by" };
        body += &format!("{use_it} {}. ", local_time(until));
    }
    if event.kind == Kind::Announced
        && event.scheduled_for.is_none_or(|w| w > now)
        && let Some(label) = schedule_label(event, now)
    {
        body += &format!("Expected {label}. ");
    }
    body += &event.text;
    Toast {
        title: event.headline(),
        body: shorten(&body, MAX_BODY_CHARS),
        footer: format!("via {} · {}", event.source, local_time(event.date)),
        url: event.url.clone(),
        // A newer notification about a product replaces the previous one.
        tag: match (event.provider, event.kind) {
            (Provider::Claude, Kind::Saved) => "claude-saved",
            (Provider::Codex, Kind::Saved) => "codex-saved",
            (Provider::Antigravity, Kind::Saved) => "antigravity-saved",
            (Provider::Claude, Kind::LimitChange) => "claude-update",
            (Provider::Codex, Kind::LimitChange) => "codex-update",
            (Provider::Antigravity, Kind::LimitChange) => "antigravity-update",
            (Provider::Claude, _) => "claude",
            (Provider::Codex, _) => "codex",
            (Provider::Antigravity, _) => "antigravity",
        },
        silent: true,
    }
}

fn schedule_label(event: &Event, now: DateTime<Utc>) -> Option<String> {
    if let Some(day) = event.scheduled_day {
        let today = now.with_timezone(&Local).date_naive();
        let short = day.format("%b %-d");
        let label = if day == today {
            format!("today ({short})")
        } else if Some(day) == today.succ_opt() {
            format!("tomorrow ({short})")
        } else {
            short.to_string()
        };
        return Some(label);
    }
    event.scheduled_for.map(|when| format!("by {}", local_time(when)))
}

/// One line about an upcoming reset, for the menu.
pub fn upcoming_line(event: &Event, now: DateTime<Utc>) -> String {
    match schedule_label(event, now) {
        Some(label) => format!("{}: expected {label}", event.provider.name()),
        None => format!("{}: reset on the way ({})", event.provider.name(), local_time(event.date)),
    }
}

/// One line about a saved reset, for the menu.
pub fn saved_line(event: &Event, now: DateTime<Utc>) -> String {
    let part = event.part.as_ref().map(|part| format!(", {part} reset")).unwrap_or_default();
    let plans = event.scope.as_ref().map(|scope| format!(" ({scope})")).unwrap_or_default();
    format!("{}{part}: {}{plans}", event.provider.name(), usable(event, now))
}

fn usable(event: &Event, now: DateTime<Utc>) -> String {
    match event.open_deadline(now) {
        Some(until) if event.some_plans() => format!("some plans until {}", local_time(until)),
        Some(until) => format!("use it by {}", local_time(until)),
        None => format!("from {}, see your usage settings for the deadline", day(event.date)),
    }
}

/// The only notification of the first run. It also shows that notifications work.
pub fn welcome(state: &State, now: DateTime<Utc>) -> Toast {
    let mut saved = state.saved(now);
    saved.retain(|event| state.settings.wants(event));
    let latest: Vec<String> = Provider::ALL
        .iter()
        .filter_map(|p| state.latest(*p).map(|e| format!("{} {}", p.name(), day(e.date))))
        .collect();
    let latest = format!("Latest resets: {}", latest.join(", "));
    let body = match saved[..] {
        [] => latest,
        [first, ref others @ ..] => {
            let part = first.part.as_ref().map(|part| format!("{part} ")).unwrap_or_default();
            let name = first.provider.name();
            let mut body = format!("Saved {part}reset for {name}: {}", usable(first, now));
            let rest = match others.len() {
                0 => latest,
                1 => "1 more saved reset is in the bell's menu".into(),
                count => format!("{count} more saved resets are in the bell's menu"),
            };
            let room = MAX_BODY_CHARS.saturating_sub(body.chars().count() + rest.chars().count());
            if let Some(scope) = &first.scope {
                body += &format!(" ({})", shorten(scope, room.saturating_sub(4).max(20)));
            }
            format!("{body}\n{rest}")
        }
    };
    Toast {
        title: "Reset Bell is on".into(),
        body,
        footer: "You will hear from it when limits are reset".into(),
        url: match saved[..] {
            [event] => event.url.clone(),
            _ => None,
        },
        tag: "app",
        silent: true,
    }
}

pub fn problem(title: &str, body: String) -> Toast {
    let title = title.into();
    Toast { title, body, footer: "Reset Bell".into(), url: None, tag: "app", silent: true }
}

pub fn sample() -> Toast {
    Toast {
        title: "Test: this is how a reset looks".into(),
        body: "The announcement's text appears here. Click to open the original post.".into(),
        footer: "Reset Bell".into(),
        url: Some("https://github.com/eric-rolph/reset-bell".into()),
        tag: "app",
        silent: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Post;

    fn now() -> DateTime<Utc> {
        "2026-12-20T00:00:00Z".parse().unwrap()
    }

    fn event(provider: Provider, kind: Kind) -> Event {
        Event {
            provider,
            kind,
            date: "2026-12-19T22:21:00Z".parse().unwrap(),
            url: Some("https://x.com/a/status/1".into()),
            text: "Enjoy.".into(),
            scope: None,
            part: None,
            usable_until: None,
            scheduled_for: None,
            scheduled_day: None,
            deadline_from: None,
            main: None,
            disputed: false,
            source: "tracker.example".into(),
        }
    }

    #[test]
    fn a_check_gives_at_most_one_notification() {
        assert!(news(&[], now()).is_none());
        let codex = event(Provider::Codex, Kind::Reset);
        assert_eq!(news(std::slice::from_ref(&codex), now()).unwrap().title, "Codex limits reset");
        let many: Vec<Event> = std::iter::repeat_n(codex, 9).collect();
        let toast = news(&many, now()).unwrap();
        assert_eq!(toast.title, "9 new resets");
        assert_eq!(toast.body.lines().count(), 4);
    }

    #[test]
    fn a_reset_for_some_plans_says_so_first() {
        let mut max = event(Provider::Claude, Kind::Reset);
        max.scope = Some("Claude Max plans".into());
        assert_eq!(one(&max, now()).body, "For Claude Max plans. Enjoy.");
        max.text = "word ".repeat(60);
        let long = one(&max, now()).body;
        assert!(long.ends_with("word…") && long.chars().count() <= MAX_BODY_CHARS, "{long}");
    }

    #[test]
    fn several_resets_name_their_plans_as_far_as_there_is_room() {
        let mut saved = event(Provider::Claude, Kind::Saved);
        saved.scope = Some("Pro, Max, Ultra, Team and seat-based Enterprise".into());
        let codex = event(Provider::Codex, Kind::Reset);
        let toast = news(&[codex.clone(), saved.clone()], now()).unwrap();
        let (first, second) = toast.body.split_once('\n').unwrap();
        assert!(first.starts_with("Claude Code: saved reset (Dec "), "{first}");
        assert!(first.ends_with(", for Pro, Max, Ultra, Team and seat-based Enterprise)"));
        assert!(second.starts_with("Codex limits reset (Dec "), "{second}");
        let full = news(&[codex, saved.clone(), saved.clone(), saved], now()).unwrap();
        assert_eq!((full.title.as_str(), full.body.lines().count()), ("4 new resets", 4));
        assert!(!full.body.contains("Pro"), "no reset is left out for the plans of another");
    }

    #[test]
    fn the_footer_stays_visible_under_a_few_resets() {
        let mut fable = event(Provider::Claude, Kind::Saved);
        fable.part = Some("Fable".into());
        fable.scope = Some("paid subscribers, more for longer tenure".into());
        let mut saved = event(Provider::Claude, Kind::Saved);
        saved.scope = Some("Pro, Max, Ultra, Team and seat-based Enterprise".into());
        for others in 1..=2 {
            let mut all = vec![fable.clone(); others];
            all.push(saved.clone());
            let body = news(&all, now()).unwrap().body;
            let rows: usize = body.lines().map(|l| l.chars().count().div_ceil(LINE_CHARS)).sum();
            assert!(rows <= LINES_BEFORE_FOOTER && body.lines().count() == all.len(), "{body}");
        }
    }

    #[test]
    fn a_saved_reset_says_how_long_and_for_whom() {
        let mut saved = event(Provider::Codex, Kind::Saved);
        let no_deadline = saved_line(&saved, now());
        assert!(no_deadline.starts_with("Codex: from Dec "), "{no_deadline}");
        assert!(no_deadline.ends_with(", see your usage settings for the deadline"));
        saved.scope = Some("Business teams".into());
        saved.part = Some("Fable".into());
        saved.usable_until = Some("2026-12-31T20:00:00Z".parse().unwrap());
        let line = saved_line(&saved, now());
        assert!(line.starts_with("Codex, Fable reset: use it by "), "{line}");
        assert!(line.ends_with("M (Business teams)"), "{line}");
        saved.deadline_from = Some(Post { key: Some("2".into()), by: "another.example".into() });
        assert!(saved_line(&saved, now()).starts_with("Codex, Fable reset: some plans until "));
        assert!(
            one(&saved, now()).body.starts_with("For Business teams. Some plans can use it until ")
        );
        let later = "2027-01-02T00:00:00Z".parse().unwrap();
        assert!(saved_line(&saved, later).starts_with("Codex, Fable reset: from Dec "));
        assert_eq!(one(&saved, later).body, "For Business teams. Enjoy.");
        // Not the end of something else that was announced in the same post.
        saved.usable_until = Some("2027-02-28T08:00:00Z".parse().unwrap());
        assert_eq!(one(&saved, now()).body, "For Business teams. Enjoy.");
    }

    #[test]
    fn without_an_official_link_there_is_none() {
        let mut odd = event(Provider::Codex, Kind::Reset);
        odd.url = None;
        assert_eq!(
            one(&odd, now()).url,
            None,
            "not even the tracker's own page, which may be hacked"
        );
    }

    #[test]
    fn a_promise_is_not_counted_as_a_reset() {
        let both = [event(Provider::Codex, Kind::Reset), event(Provider::Claude, Kind::Announced)];
        assert_eq!(news(&both, now()).unwrap().title, "2 reset updates");
    }

    #[test]
    fn welcome_mentions_saved_resets_that_can_still_be_used() {
        let now = now();
        let mut saved = event(Provider::Claude, Kind::Saved);
        saved.usable_until = Some("2026-12-25T07:59:00Z".parse().unwrap());
        let mut state = State::default();
        assert!(state.absorb(vec![saved, event(Provider::Codex, Kind::Reset)], now).is_empty());
        let toast = welcome(&state, now);
        assert!(toast.body.starts_with("Saved reset for Claude Code: use it by Dec 2"));
        assert!(toast.body.contains("Codex Dec 19"), "{}", toast.body);
        assert_eq!(toast.url.as_deref(), Some("https://x.com/a/status/1"));
    }

    #[test]
    fn welcome_has_room_for_one_saved_reset_and_counts_the_others() {
        let now = now();
        let mut saved = event(Provider::Claude, Kind::Saved);
        saved.usable_until = Some("2026-12-25T07:59:00Z".parse().unwrap());
        saved.scope = Some("Pro, Max, Ultra, Team and seat-based Enterprise".into());
        let mut state = State::default();
        state.absorb(vec![saved, event(Provider::Codex, Kind::Saved)], now);
        let toast = welcome(&state, now);
        assert!(toast.body.contains(" (Pro, Max, Ultra"), "{}", toast.body);
        assert!(toast.body.ends_with(")\n1 more saved reset is in the bell's menu"));
        assert_eq!(toast.url, None, "there is more than one announcement");
        let height: usize =
            toast.body.lines().map(|l| l.chars().count().div_ceil(LINE_CHARS)).sum();
        assert!(height <= MAX_LINES, "{}", toast.body);
    }

    #[test]
    fn day_only_announcement_omits_clock_time() {
        let mut upcoming = event(Provider::Codex, Kind::Announced);
        upcoming.scheduled_for = Some("2026-12-30T07:59:59Z".parse().unwrap());
        upcoming.scheduled_day = chrono::NaiveDate::from_ymd_opt(2026, 12, 29);
        let now: DateTime<Utc> = "2026-12-29T22:00:00Z".parse().unwrap();
        let line = upcoming_line(&upcoming, now);
        assert!(line.starts_with("Codex: expected ") && line.contains("Dec 29"), "{line}");
        let after_colon = line.split_once(": ").unwrap().1;
        assert!(!after_colon.contains(':'), "no clock time after provider: {line}");
        assert!(!line.contains("AM") && !line.contains("PM"), "{line}");
        let toast = one(&upcoming, now);
        assert!(
            toast.body.starts_with("Expected ") && toast.body.contains("Dec 29"),
            "{}",
            toast.body
        );
        assert!(!toast.body.contains("1:00 AM"), "{}", toast.body);
    }
}
