//! Reset events, how reports of the same reset are merged, and what is worth a notification.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// Vendors often post again when a reset has reached everyone, up to 18 hours after the first post.
/// Separate resets come a day or more apart; the only closer pair on record (Codex, July 2026) was
/// 12 hours apart, and missing the second of such a pair is better than announcing resets twice.
const SAME_RESET_WINDOW: Duration = Duration::hours(19);
/// Trackers sometimes disagree on whether a reset is a saved one. A real second reset of the other
/// kind can follow within a day, so this window is shorter.
const OTHER_KIND_WINDOW: Duration = Duration::hours(6);
/// One announcement link identifies one reset, unless it turns up again much later.
const SAME_LINK_WINDOW: Duration = Duration::days(14);
/// Older resets are history (a tracker filling in its archive, or a long time offline).
const NEWS_WINDOW: Duration = Duration::days(3);
/// A saved reset that can still be used stays worth mentioning for longer.
const CLAIMABLE_WINDOW: Duration = Duration::days(30);
/// Tolerates small clock differences; anything dated further ahead waits until its time comes.
const CLOCK_SKEW: Duration = Duration::minutes(10);
const MAX_EVENTS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Antigravity];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex",
            Provider::Antigravity => "Antigravity",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Limits went back to full for everyone concerned.
    Reset,
    /// A "banked" or "saved" reset that each user applies when they want it.
    Saved,
    /// The vendor said a reset is coming.
    Announced,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub provider: Provider,
    pub kind: Kind,
    pub date: DateTime<Utc>,
    pub url: Option<String>,
    pub text: String,
    /// The plans concerned, when the reset is not for everyone.
    #[serde(default)]
    pub scope: Option<String>,
    pub usable_until: Option<DateTime<Utc>>,
    /// First reported as a normal reset, and only later as one to save.
    #[serde(default)]
    pub corrected: bool,
    /// Host name of the tracker that reported it.
    pub source: String,
}

impl Event {
    pub fn landed(&self) -> bool {
        self.kind != Kind::Announced
    }

    fn claimable(&self, now: DateTime<Utc>) -> bool {
        self.kind == Kind::Saved
            && self.usable_until.is_some_and(|until| until > now)
            && now - self.date <= CLAIMABLE_WINDOW
    }

    pub fn headline(&self) -> String {
        let name = self.provider.name();
        match self.kind {
            Kind::Reset => format!("{name} limits reset"),
            Kind::Saved => format!("{name}: saved reset available"),
            Kind::Announced => format!("{name}: a reset is on the way"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub claude: bool,
    pub codex: bool,
    pub antigravity: bool,
    pub announced: bool,
    pub sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { claude: true, codex: true, antigravity: true, announced: true, sound: false }
    }
}

impl Settings {
    pub fn provider_mut(&mut self, provider: Provider) -> &mut bool {
        match provider {
            Provider::Claude => &mut self.claude,
            Provider::Codex => &mut self.codex,
            Provider::Antigravity => &mut self.antigravity,
        }
    }

    fn wants(&self, event: &Event) -> bool {
        let provider = match event.provider {
            Provider::Claude => self.claude,
            Provider::Codex => self.codex,
            Provider::Antigravity => self.antigravity,
        };
        provider && (event.landed() || self.announced)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub settings: Settings,
    /// False until the first successful check, which records history without announcing it.
    pub initialized: bool,
    pub last_success: Option<DateTime<Utc>>,
    pub outage_reported: bool,
    /// Failed checks in a row since the app started.
    #[serde(skip)]
    pub failed_checks: u32,
    /// Every known event, newest first.
    pub events: Vec<Event>,
}

impl State {
    /// Records freshly fetched events (in order of source preference) and returns the ones to
    /// notify about, oldest first. The first run only records history.
    pub fn absorb(&mut self, mut incoming: Vec<Event>, now: DateTime<Utc>) -> Vec<Event> {
        let first_run = !self.initialized;
        self.initialized = true;

        // Resets that happened take precedence over the posts that promised them. Older reports come
        // first, so that a later confirmation does not count as the time of the reset and hide the next
        // one. Within an hour the order stays as it is: the preferred source first.
        incoming.sort_by_key(|event| (!event.landed(), event.date.timestamp().div_euclid(3600)));
        let mut added = Vec::new();
        for event in incoming {
            if event.date > now + CLOCK_SKEW {
                continue;
            }
            match self.events.iter_mut().find(|known| describes_same_reset(known, &event)) {
                Some(known) => {
                    // Another tracker may say more clearly that this post is about a reset to save.
                    if known.kind == Kind::Reset
                        && event.kind == Kind::Saved
                        && event.usable_until.is_some()
                        && same_link(known, &event)
                    {
                        known.kind = Kind::Saved;
                        known.corrected = true;
                    }
                    if known.kind == Kind::Saved {
                        known.usable_until = known.usable_until.or(event.usable_until);
                    }
                }
                None => {
                    added.push(self.events.len());
                    self.events.push(event);
                }
            }
        }
        // Copied only now, with everything that the other trackers added.
        let mut fresh: Vec<Event> = added.into_iter().map(|i| self.events[i].clone()).collect();
        self.events.sort_by_key(|event| std::cmp::Reverse(event.date));
        self.events.truncate(MAX_EVENTS);

        fresh.retain(|event| {
            let recent = now - event.date <= NEWS_WINDOW;
            !first_run && self.settings.wants(event) && (recent || event.claimable(now))
        });
        fresh.sort_by_key(|event| event.date);
        fresh
    }

    /// The newest saved reset of each product that can still be used.
    pub fn claimable(&self, now: DateTime<Utc>) -> Vec<&Event> {
        let newest = |provider| {
            self.events.iter().find(|event| event.provider == provider && event.claimable(now))
        };
        Provider::ALL
            .into_iter()
            .filter_map(newest)
            .filter(|event| self.settings.wants(event))
            .collect()
    }

    pub fn latest(&self, provider: Provider) -> Option<&Event> {
        self.events.iter().find(|event| event.provider == provider && event.landed())
    }
}

fn describes_same_reset(known: &Event, new: &Event) -> bool {
    if known.provider != new.provider {
        return false;
    }
    let apart = (known.date - new.date).abs();
    let same_link = same_link(known, new) && apart <= SAME_LINK_WINDOW;
    match (known.landed(), new.landed()) {
        (true, true) | (false, false) => {
            // Trackers may also list the confirmation of a corrected one as a normal reset.
            let same_kind = known.kind == new.kind || known.corrected;
            let window = if same_kind { SAME_RESET_WINDOW } else { OTHER_KIND_WINDOW };
            same_link || apart <= window
        }
        // The promised reset has already landed, so the promise is no longer news.
        (true, false) => same_link || (known.date >= new.date && apart <= NEWS_WINDOW),
        // A reset landing is news even though it was announced earlier.
        (false, true) => false,
    }
}

fn same_link(one: &Event, other: &Event) -> bool {
    one.url.is_some() && one.url.as_deref().map(link_key) == other.url.as_deref().map(link_key)
}

/// Trackers link the same X post in different ways (x.com, twitter.com, tracking parameters),
/// so posts are compared by their numeric id.
fn link_key(url: &str) -> &str {
    if let Some((_, rest)) = url.split_once("/status/") {
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        if digits > 0 {
            return &rest[..digits];
        }
    }
    url.split(['?', '#']).next().unwrap_or(url).trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn event(provider: Provider, kind: Kind, date: &str, url: &str) -> Event {
        Event {
            provider,
            kind,
            date: at(date),
            url: Some(url.into()),
            text: String::new(),
            scope: None,
            usable_until: None,
            corrected: false,
            source: "test".into(),
        }
    }

    fn running() -> State {
        State { initialized: true, ..State::default() }
    }

    const NOW: &str = "2026-12-20T00:10:00Z";
    use Kind::*;
    use Provider::*;

    #[test]
    fn one_reset_reported_by_several_trackers_notifies_once() {
        let mut state = running();
        let first = state.absorb(
            vec![
                event(Codex, Reset, "2026-12-19T22:21:11Z", "https://x.com/a/status/200"),
                event(
                    Codex,
                    Reset,
                    "2026-12-19T22:21:11Z",
                    "https://twitter.com/a/status/200?s=20",
                ),
                event(Codex, Reset, "2026-12-19T22:00:00Z", "https://example.com/other"),
            ],
            at(NOW),
        );
        assert_eq!(first.len(), 1);
        // A slower tracker lists it on a later check.
        let late = event(Codex, Reset, "2026-12-20T00:00:07Z", "https://x.com/a/status/100");
        assert!(state.absorb(vec![late], at(NOW)).is_empty());
    }

    #[test]
    fn a_confirmation_post_is_not_a_second_reset() {
        let mut state = running();
        let first = event(Codex, Reset, "2026-12-19T06:55:00Z", "https://x.com/a/status/1");
        assert_eq!(state.absorb(vec![first], at("2026-12-19T07:10:00Z")).len(), 1);
        let done = event(Codex, Reset, "2026-12-20T00:05:00Z", "https://x.com/a/status/2");
        assert!(state.absorb(vec![done], at(NOW)).is_empty());
    }

    #[test]
    fn daily_resets_are_all_reported() {
        let new = running().absorb(
            vec![
                event(Codex, Reset, "2026-12-19T22:00:00Z", "https://x.com/a/status/2"),
                event(Codex, Reset, "2026-12-19T01:30:00Z", "https://x.com/a/status/1"),
            ],
            at(NOW),
        );
        assert_eq!(new.len(), 2);
        assert!(new[0].date < new[1].date, "oldest first");
    }

    #[test]
    fn a_saved_reset_later_the_same_day_is_separate() {
        let new = running().absorb(
            vec![
                event(Codex, Reset, "2026-12-19T03:35:00Z", "https://x.com/a/status/1"),
                event(Codex, Saved, "2026-12-19T19:19:00Z", "https://x.com/a/status/2"),
            ],
            at(NOW),
        );
        assert_eq!(new.len(), 2);
    }

    /// A broken tracker that lists a brand-new reset at every check must not cause a flood.
    #[test]
    fn a_misbehaving_tracker_cannot_flood() {
        let mut state = running();
        let mut now = at(NOW);
        let mut sent = 0;
        for minute in 0..(24 * 6) {
            let kind = [Reset, Saved, Announced][minute % 3];
            let mut fake = event(Codex, kind, NOW, &format!("https://x.com/a/status/{minute}"));
            fake.date = now;
            sent += state.absorb(vec![fake], now).len();
            now += Duration::minutes(10);
        }
        assert!(sent <= 6, "{sent} notifications in a day");
    }

    /// Seen together after a pause, a reset and its confirmation count from the first of the two. The next
    /// reset, 22 hours after the first and 12 after the confirmation, is then still news.
    #[test]
    fn a_confirmation_does_not_hide_the_next_reset() {
        let mut state = running();
        let first = event(Codex, Reset, "2026-10-22T06:55:00Z", "https://x.com/a/status/1");
        let done = event(Codex, Reset, "2026-10-22T17:00:00Z", "https://x.com/a/status/2");
        let next = event(Codex, Reset, "2026-10-23T04:46:00Z", "https://x.com/a/status/3");
        let both = vec![done, first];
        assert_eq!(state.absorb(both.clone(), at("2026-10-22T18:00:00Z")).len(), 1);
        let all = [vec![next.clone()], both].concat();
        assert_eq!(state.absorb(all, at("2026-10-23T05:00:00Z")), vec![next]);
    }

    #[test]
    fn a_better_report_of_the_same_post_corrects_the_history() {
        let mut state = running();
        let vague = event(Claude, Reset, "2026-12-19T19:00:00Z", "https://x.com/a/status/1");
        let mut exact = event(Claude, Saved, "2026-12-19T19:00:30Z", "https://x.com/a/status/1");
        exact.usable_until = Some(at("2026-12-25T07:59:00Z"));
        assert_eq!(state.absorb(vec![vague], at(NOW)).len(), 1);
        assert!(state.absorb(vec![exact.clone()], at(NOW)).is_empty(), "no second notification");
        assert_eq!(state.claimable(at(NOW)).len(), 1);

        // Another post is another matter, even when it counts as the same reset.
        let mut state = running();
        let normal = event(Claude, Reset, "2026-12-19T16:00:00Z", "https://x.com/a/status/2");
        state.absorb(vec![normal], at(NOW));
        state.absorb(vec![exact], at(NOW));
        assert_eq!(state.events[0].kind, Reset);
    }

    /// The times are those of two real posts, listed as a normal and later as a saved reset.
    #[test]
    fn a_correction_does_not_make_the_confirmation_news() {
        let mut state = running();
        let vague = event(Codex, Reset, "2026-10-07T19:19:00Z", "https://x.com/a/status/1");
        let done = event(Codex, Reset, "2026-10-08T03:44:00Z", "https://x.com/a/status/2");
        let mut exact = Event { kind: Saved, ..vague.clone() };
        exact.usable_until = Some(at("2026-11-07T19:00:00Z"));
        assert_eq!(state.absorb(vec![vague], at("2026-10-07T19:30:00Z")).len(), 1);
        assert!(state.absorb(vec![done.clone()], at("2026-10-08T03:50:00Z")).is_empty());
        assert!(state.absorb(vec![exact], at("2026-10-08T04:00:00Z")).is_empty());
        assert!(state.absorb(vec![done], at("2026-10-08T05:00:00Z")).is_empty());
    }

    #[test]
    fn a_notification_says_what_all_trackers_know() {
        // Dated in different hours, so the less exact report comes first.
        let vague = event(Claude, Reset, "2026-12-14T18:59:00Z", "https://x.com/a/status/1");
        let mut exact = event(Claude, Saved, "2026-12-14T19:00:00Z", "https://x.com/a/status/1");
        exact.usable_until = Some(at("2026-12-25T07:59:00Z"));
        let new = running().absorb(vec![vague, exact.clone()], at(NOW));
        assert_eq!(new.len(), 1, "days old, but there is still time to use it");
        assert_eq!((new[0].kind, new[0].usable_until), (Saved, exact.usable_until));

        // The deadline of another post does not belong to a normal reset.
        let normal = event(Claude, Reset, "2026-12-19T16:00:00Z", "https://x.com/a/status/2");
        exact.date = at("2026-12-19T19:00:00Z");
        let new = running().absorb(vec![normal, exact], at(NOW));
        assert_eq!((new[0].kind, new[0].usable_until), (Reset, None));
    }

    #[test]
    fn providers_never_merge() {
        let new = running().absorb(
            vec![
                event(Codex, Reset, "2026-12-19T22:00:00Z", "https://x.com/a/status/2"),
                event(Antigravity, Reset, "2026-12-19T22:06:00Z", "https://x.com/b/status/3"),
            ],
            at(NOW),
        );
        assert_eq!(new.len(), 2);
    }

    #[test]
    fn announcement_then_landing_gives_two_notifications() {
        let mut state = running();
        let promise = event(Codex, Announced, "2026-12-19T05:41:00Z", "https://x.com/a/status/100");
        assert_eq!(state.absorb(vec![promise.clone()], at("2026-12-19T06:00:00Z")).len(), 1);
        let landed = event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/200");
        let new = state.absorb(vec![promise, landed.clone()], at(NOW));
        assert_eq!(new, vec![landed]);
    }

    #[test]
    fn announcement_is_dropped_once_the_reset_has_landed() {
        let new = running().absorb(
            vec![
                event(Codex, Announced, "2026-12-19T05:41:00Z", "https://x.com/a/status/100"),
                event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/200"),
            ],
            at(NOW),
        );
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].kind, Reset);
    }

    #[test]
    fn first_run_only_records_and_knows_what_is_still_claimable() {
        let mut saved = event(Claude, Saved, "2026-12-18T19:00:00Z", "https://example.com/holiday");
        saved.usable_until = Some(at("2026-12-25T07:59:00Z"));
        let mut expired = event(Claude, Saved, "2026-12-01T19:00:00Z", "https://example.com/old");
        expired.usable_until = Some(at("2026-12-10T22:00:00Z"));
        let recent = event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/200");
        let mut state = State::default();
        assert!(state.absorb(vec![recent, saved.clone(), expired], at(NOW)).is_empty());
        assert_eq!(state.events.len(), 3);
        assert_eq!(state.claimable(at(NOW)), vec![&saved]);
        assert!(state.claimable(at("2026-12-26T00:00:00Z")).is_empty());
        state.settings.claude = false;
        assert!(state.claimable(at(NOW)).is_empty(), "muted");
    }

    #[test]
    fn old_entries_added_to_an_archive_stay_quiet() {
        let old = event(Codex, Reset, "2026-11-01T00:00:00Z", "https://x.com/a/status/9");
        assert!(running().absorb(vec![old], at(NOW)).is_empty());
    }

    #[test]
    fn future_events_wait_for_their_time() {
        let mut state = running();
        let ahead = event(Codex, Reset, "2026-12-20T03:00:00Z", "https://x.com/a/status/9");
        assert!(state.absorb(vec![ahead.clone()], at(NOW)).is_empty());
        assert_eq!(state.absorb(vec![ahead], at("2026-12-20T03:01:00Z")).len(), 1);
    }

    #[test]
    fn muted_products_are_recorded_without_a_notification() {
        let mut state = running();
        *state.settings.provider_mut(Codex) = false;
        state.settings.announced = false;
        let new = state.absorb(
            vec![
                event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/200"),
                event(Claude, Announced, "2026-12-19T22:21:00Z", "https://x.com/c/status/300"),
            ],
            at(NOW),
        );
        assert!(new.is_empty());
        assert!(state.latest(Codex).is_some());
        assert!(state.latest(Claude).is_none(), "an announcement is not a reset");
    }

    #[test]
    fn state_survives_a_round_trip() {
        let mut state = running();
        state.absorb(
            vec![event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/2")],
            at(NOW),
        );
        let json = serde_json::to_string(&state).unwrap();
        let mut back: State = serde_json::from_str(&json).unwrap();
        assert_eq!(back.events, state.events);
        let again = event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/2");
        assert!(back.absorb(vec![again], at(NOW)).is_empty());
    }
}
