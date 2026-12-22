//! What the notifications say.

use crate::feeds::shorten;
use crate::model::{Event, Kind, Provider, State};
use chrono::{DateTime, Local, Utc};

/// Fits the four lines that Windows shows, where longer text is cut off in the middle of a word. Apple's
/// banners have four lines in all, and the last one names the tracker.
const MAX_BODY_CHARS: usize = if cfg!(target_vendor = "apple") { 110 } else { 150 };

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
pub fn news(events: &[Event]) -> Option<Toast> {
    match events {
        [] => None,
        [event] => Some(one(event)),
        several => {
            let lines: Vec<String> = several
                .iter()
                .rev()
                .take(4)
                .map(|event| format!("{} ({})", event.headline(), day(event.date)))
                .collect();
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

pub fn one(event: &Event) -> Toast {
    let mut body = String::new();
    if let Some(scope) = &event.scope {
        body += &format!("For {scope}. ");
    }
    if let Some(until) = event.usable_until {
        body += &format!("Use it by {}. ", local_time(until));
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
            (Provider::Claude, _) => "claude",
            (Provider::Codex, _) => "codex",
            (Provider::Antigravity, _) => "antigravity",
        },
        silent: true,
    }
}

/// The only notification of the first run. It also shows that notifications work.
pub fn welcome(state: &State, now: DateTime<Utc>) -> Toast {
    let claimable = state.claimable(now);
    let mut lines = Vec::new();
    for event in &claimable {
        if let Some(until) = event.usable_until {
            let name = event.provider.name();
            lines.push(format!("{name} saved reset: use it by {}", local_time(until)));
        }
    }
    let latest: Vec<String> = Provider::ALL
        .iter()
        .filter_map(|p| state.latest(*p).map(|e| format!("{} {}", p.name(), day(e.date))))
        .collect();
    lines.push(format!("Latest resets: {}", latest.join(", ")));
    Toast {
        title: "Reset Bell is on".into(),
        body: lines.join("\n"),
        footer: "You will hear from it when limits are reset".into(),
        url: match claimable[..] {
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

    fn event(provider: Provider, kind: Kind) -> Event {
        Event {
            provider,
            kind,
            date: "2026-12-19T22:21:00Z".parse().unwrap(),
            url: Some("https://x.com/a/status/1".into()),
            text: "Enjoy.".into(),
            scope: None,
            usable_until: None,
            corrected: false,
            source: "tracker.example".into(),
        }
    }

    #[test]
    fn a_check_gives_at_most_one_notification() {
        assert!(news(&[]).is_none());
        let codex = event(Provider::Codex, Kind::Reset);
        assert_eq!(news(std::slice::from_ref(&codex)).unwrap().title, "Codex limits reset");
        let many: Vec<Event> = std::iter::repeat_n(codex, 9).collect();
        let toast = news(&many).unwrap();
        assert_eq!(toast.title, "9 new resets");
        assert_eq!(toast.body.lines().count(), 4);
    }

    #[test]
    fn a_reset_for_some_plans_says_so_first() {
        let mut max = event(Provider::Claude, Kind::Reset);
        max.scope = Some("Claude Max plans".into());
        assert_eq!(one(&max).body, "For Claude Max plans. Enjoy.");
        max.text = "word ".repeat(60);
        let long = one(&max).body;
        assert!(long.ends_with("word…") && long.chars().count() <= MAX_BODY_CHARS, "{long}");
    }

    #[test]
    fn without_an_official_link_there_is_none() {
        let mut odd = event(Provider::Codex, Kind::Reset);
        odd.url = None;
        assert_eq!(one(&odd).url, None, "not even the tracker's own page, which may be hacked");
    }

    #[test]
    fn a_promise_is_not_counted_as_a_reset() {
        let both = [event(Provider::Codex, Kind::Reset), event(Provider::Claude, Kind::Announced)];
        assert_eq!(news(&both).unwrap().title, "2 reset updates");
    }

    #[test]
    fn welcome_mentions_saved_resets_that_can_still_be_used() {
        let now = "2026-12-20T00:00:00Z".parse().unwrap();
        let mut saved = event(Provider::Claude, Kind::Saved);
        saved.usable_until = Some("2026-12-25T07:59:00Z".parse().unwrap());
        let mut state = State::default();
        assert!(state.absorb(vec![saved, event(Provider::Codex, Kind::Reset)], now).is_empty());
        let toast = welcome(&state, now);
        assert!(toast.body.starts_with("Claude Code saved reset: use it by Dec 2"));
        assert!(toast.body.contains("Codex Dec 19"), "{}", toast.body);
        assert_eq!(toast.url.as_deref(), Some("https://x.com/a/status/1"));
    }
}
