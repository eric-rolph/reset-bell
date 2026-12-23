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
/// A saved reset that may still be usable stays news for longer.
const SAVED_NEWS_WINDOW: Duration = Duration::days(30);
/// OpenAI's saved resets last 30 days, according to the ChatGPT release notes of June 11, 2026, and can
/// arrive a day after the announcement. An offer can set another period. The only one so far was shorter,
/// so look at this again if OpenAI ever gives a saved reset for longer.
const SAVED_LASTS: Duration = Duration::days(31);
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
    /// What is reset, when that is not everything: "Fable" if only that model's weekly limit is.
    #[serde(default)]
    pub part: Option<String>,
    /// As a tracker gave it. `deadline` is the one to show.
    pub usable_until: Option<DateTime<Utc>>,
    /// The tracker that gave `usable_until`, if it was not `source`.
    #[serde(default)]
    pub deadline_by: Option<String>,
    /// `usable_until` is from another post about this reset, so it may not hold for all plans.
    #[serde(default)]
    pub some_plans: bool,
    /// Host name of the tracker that reported it.
    pub source: String,
}

impl Event {
    pub fn landed(&self) -> bool {
        self.kind != Kind::Announced
    }

    /// When a saved reset runs out, if that is known. A tracker once took the end of another offer in the
    /// same post for it, four weeks too late, so for Codex a date beyond OpenAI's own limit does not count.
    pub fn deadline(&self) -> Option<DateTime<Utc>> {
        self.usable_until.filter(|until| {
            let lasts = *until - self.date;
            lasts > Duration::zero() && (self.provider != Provider::Codex || lasts <= SAVED_LASTS)
        })
    }

    /// Until when a saved reset is listed as one that the user may still have. `None` for other events.
    pub fn listed_until(&self) -> Option<DateTime<Utc>> {
        (self.kind == Kind::Saved).then(|| self.deadline().unwrap_or(self.date + SAVED_LASTS))
    }

    fn may_be_usable(&self, now: DateTime<Utc>) -> bool {
        self.listed_until().is_some_and(|until| until > now)
    }

    pub fn headline(&self) -> String {
        let name = self.provider.name();
        let part = self.part.as_ref().map(|part| format!("{part} ")).unwrap_or_default();
        match self.kind {
            Kind::Reset => format!("{name} {part}limits reset"),
            Kind::Saved => format!("{name}: saved {part}reset available"),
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

    pub(crate) fn wants(&self, event: &Event) -> bool {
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
                Some(known) => learn(known, event),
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
            let age = now - event.date;
            let news = match event.kind {
                Kind::Saved => age <= SAVED_NEWS_WINDOW && event.may_be_usable(now),
                Kind::Reset | Kind::Announced => age <= NEWS_WINDOW,
            };
            !first_run && self.settings.wants(event) && news
        });
        fresh.sort_by_key(|event| event.date);
        fresh
    }

    /// Every saved reset that the user may still have, the first one to run out first. Also those of
    /// products without notifications, like everything else that the menu shows.
    pub fn saved(&self, now: DateTime<Utc>) -> Vec<&Event> {
        let mut saved: Vec<&Event> =
            self.events.iter().filter(|event| event.may_be_usable(now)).collect();
        saved.sort_by_key(|event| event.listed_until());
        saved
    }

    pub fn latest(&self, provider: Provider) -> Option<&Event> {
        self.events.iter().find(|event| event.provider == provider && event.landed())
    }
}

/// Adds what another report of the same reset says to the one that is known.
fn learn(known: &mut Event, report: Event) {
    let same_post = same_link(known, &report);
    let own = known.source == report.source;
    let by = (!own).then(|| report.source.clone());
    // Another tracker may say more clearly that this post is about a reset to save.
    if same_post && known.kind == Kind::Reset && report.kind == Kind::Saved {
        known.kind = Kind::Saved;
    }
    // A post can also promise the next reset, which may have other plans and dates.
    let same = same_post && known.kind == report.kind;
    if known.kind == Kind::Saved {
        // Any deadline is better than none, and one from the same post is better than one from another.
        // Trackers also correct the one they gave, or withdraw it.
        let stated = report.deadline().is_some();
        let better = known.deadline().is_none() || (same && (known.some_plans || own));
        let corrected = same && !known.some_plans && known.deadline_by == by;
        if (stated && better) || corrected {
            known.usable_until = report.usable_until;
            known.deadline_by = by;
            known.some_plans = stated && !same_post;
        }
    }
    // Only one of them may name the plans. Two posts can be about different plans.
    if same {
        if report.scope.is_some() && (own || known.scope.is_none()) {
            known.scope = report.scope;
        }
        known.part = known.part.take().or(report.part);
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
            let window = if known.kind == new.kind { SAME_RESET_WINDOW } else { OTHER_KIND_WINDOW };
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
            part: None,
            usable_until: None,
            deadline_by: None,
            some_plans: false,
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
        assert_eq!(state.saved(at(NOW)).len(), 1);

        // Another post is another matter, even when it counts as the same reset.
        let mut state = running();
        let normal = event(Claude, Reset, "2026-12-19T16:00:00Z", "https://x.com/a/status/2");
        state.absorb(vec![normal], at(NOW));
        state.absorb(vec![exact], at(NOW));
        assert_eq!(state.events[0].kind, Reset);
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
    fn first_run_only_records_and_knows_what_is_still_usable() {
        let mut saved = event(Claude, Saved, "2026-12-18T19:00:00Z", "https://example.com/holiday");
        saved.usable_until = Some(at("2026-12-25T07:59:00Z"));
        let mut expired = event(Claude, Saved, "2026-12-01T19:00:00Z", "https://example.com/old");
        expired.usable_until = Some(at("2026-12-10T22:00:00Z"));
        let recent = event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/200");
        let mut state = State::default();
        assert!(state.absorb(vec![recent, saved.clone(), expired], at(NOW)).is_empty());
        assert_eq!(state.events.len(), 3);
        assert_eq!(state.saved(at(NOW)), vec![&saved]);
        assert!(state.saved(at("2026-12-26T00:00:00Z")).is_empty());
        state.settings.claude = false;
        assert_eq!(state.saved(at(NOW)), vec![&saved], "without notifications, but still usable");
    }

    /// As it was on this day: only the newest of each product was mentioned, and only with a deadline.
    #[test]
    fn every_saved_reset_that_may_be_usable_is_listed_soonest_first() {
        let saved = |provider, date: &str, until: Option<&str>| {
            let mut event = event(provider, Saved, date, &format!("https://example.com/{date}"));
            event.usable_until = until.map(at);
            event
        };
        let holiday = saved(Claude, "2026-12-18T19:00:00Z", Some("2026-12-25T07:59:00Z"));
        let fable = saved(Claude, "2026-11-09T19:21:45Z", Some("2027-03-09T07:59:00Z"));
        let undated = saved(Codex, "2026-11-26T02:50:10Z", None);
        let too_old = saved(Codex, "2026-11-12T21:59:39Z", None);
        // OpenAI's offer ended after a week. The tracker's date belonged to something else in the post.
        let doubtful = saved(Codex, "2026-11-24T18:43:21Z", Some("2026-12-31T08:00:00Z"));
        assert_eq!(doubtful.deadline(), None);
        assert_eq!(holiday.deadline(), holiday.usable_until);
        assert_eq!(fable.deadline(), fable.usable_until, "OpenAI's limit is not Anthropic's");

        let mut state = State::default();
        let all = [&fable, &undated, &too_old, &doubtful, &holiday];
        state.absorb(all.map(Event::clone).to_vec(), at(NOW));
        assert_eq!(state.saved(at(NOW)), vec![&holiday, &doubtful, &undated, &fable]);
        assert_eq!(state.saved(at("2026-12-28T00:00:00Z")), vec![&fable]);
        assert!(state.saved(at("2027-03-10T00:00:00Z")).is_empty());
    }

    #[test]
    fn only_a_saved_reset_that_may_be_usable_is_news() {
        let mut gone = event(Claude, Saved, "2026-12-18T19:00:00Z", "https://x.com/a/status/1");
        gone.usable_until = Some(at("2026-12-19T19:00:00Z"));
        assert!(running().absorb(vec![gone], at(NOW)).is_empty(), "a day old, but over");
        let undated = event(Codex, Saved, "2026-12-10T19:00:00Z", "https://x.com/a/status/2");
        assert_eq!(running().absorb(vec![undated], at(NOW)).len(), 1, "after ten days offline");
    }

    #[test]
    fn trackers_complete_and_correct_each_other() {
        let mut state = running();
        let post = "https://x.com/a/status/1";
        let mut vague = event(Codex, Saved, "2026-12-18T18:00:00Z", post);
        vague.source = "first".into();
        vague.usable_until = Some(at("2027-02-28T08:00:00Z"));
        let mut other_post =
            event(Codex, Saved, "2026-12-18T18:30:00Z", "https://x.com/a/status/2");
        other_post.scope = Some("Max".into());
        other_post.part = Some("Fable".into());
        let mut exact = event(Codex, Saved, "2026-12-18T18:00:00Z", post);
        exact.source = "second".into();
        exact.scope = Some("Business teams".into());
        exact.part = Some("weekly".into());
        exact.usable_until = Some(at("2026-12-25T18:00:00Z"));
        let new = state.absorb(vec![vague.clone(), other_post, exact.clone()], at(NOW));
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].scope.as_deref(), Some("Business teams"));
        assert_eq!(new[0].part.as_deref(), Some("weekly"));
        assert_eq!(new[0].deadline(), exact.usable_until, "instead of an impossible one");

        // Later the first tracker is more exact. The second one, which it is preferred to, is not.
        vague.scope = Some("Business".into());
        vague.usable_until = Some(at("2026-12-24T18:00:00Z"));
        exact.scope = Some("everybody".into());
        exact.usable_until = Some(at("2026-12-30T18:00:00Z"));
        assert!(state.absorb(vec![vague.clone(), exact], at(NOW)).is_empty());
        assert_eq!(state.events[0].scope, vague.scope);
        assert_eq!(state.events[0].usable_until, vague.usable_until);
    }

    #[test]
    fn a_deadline_from_another_post_is_for_some_plans() {
        let mut everyone = event(Claude, Saved, "2026-12-18T18:00:00Z", "https://x.com/a/status/1");
        everyone.source = "first".into();
        everyone.scope = Some("paid subscribers".into());
        let mut ultra = event(Claude, Saved, "2026-12-18T18:30:00Z", "https://x.com/b/status/2");
        ultra.source = "second".into();
        ultra.usable_until = Some(at("2027-03-09T07:59:00Z"));
        let mut state = running();
        let new = state.absorb(vec![everyone.clone(), ultra.clone()], at(NOW));
        assert_eq!(new.len(), 1);
        assert!(new[0].some_plans && new[0].deadline() == ultra.usable_until);
        let learned = state.events.clone();
        state.absorb(vec![ultra.clone(), everyone.clone()], at(NOW));
        assert_eq!(state.events, learned, "the same on every check");

        // Version 1.0.1 kept such a deadline as if it were the first tracker's own.
        state.events[0].deadline_by = None;
        state.events[0].some_plans = false;
        state.absorb(vec![everyone.clone(), ultra.clone()], at(NOW));
        assert_eq!(state.events, learned);

        // Then somebody gives the one of the post itself.
        let mut exact = everyone.clone();
        exact.source = "third".into();
        exact.usable_until = Some(at("2026-12-25T07:59:00Z"));
        state.absorb(vec![everyone.clone(), ultra.clone(), exact.clone()], at(NOW));
        assert!(!state.events[0].some_plans && state.events[0].deadline() == exact.usable_until);
        // And corrects it.
        exact.usable_until = Some(at("2026-12-26T07:59:00Z"));
        state.absorb(vec![everyone, ultra, exact.clone()], at(NOW));
        assert_eq!(state.events[0].deadline(), exact.usable_until);
    }

    #[test]
    fn a_deadline_before_the_reset_is_a_mistake() {
        let mut state = running();
        let mut wrong_year =
            event(Claude, Saved, "2026-12-19T22:21:00Z", "https://x.com/a/status/1");
        wrong_year.usable_until = Some(at("2026-01-05T07:59:00Z"));
        let new = state.absorb(vec![wrong_year.clone()], at(NOW));
        assert_eq!((new.len(), new[0].deadline()), (1, None));
        let mut right = wrong_year.clone();
        right.source = "second".into();
        right.usable_until = Some(at("2027-01-05T07:59:00Z"));
        for _ in 0..2 {
            state.absorb(vec![wrong_year.clone(), right.clone()], at(NOW));
            assert_eq!(state.events[0].deadline(), right.usable_until);
        }
    }

    #[test]
    fn a_reset_does_not_take_the_plans_of_the_next_one() {
        let done = event(Codex, Reset, "2026-12-19T22:21:00Z", "https://x.com/a/status/1");
        let mut next = event(Codex, Announced, "2026-12-19T22:21:00Z", "https://x.com/a/status/1");
        next.scope = Some("Business".into());
        let new = running().absorb(vec![next, done], at(NOW));
        assert_eq!((new.len(), &new[0].scope), (1, &None));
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
