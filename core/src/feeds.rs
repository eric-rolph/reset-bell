//! The trackers, and how their public RSS and Atom feeds are turned into events.

use crate::model::{Event, Kind, Provider};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Timelike, Utc};

/// Four times the largest real feed. The phone apps stop downloading at the same size.
pub const MAX_FEED_BYTES: u64 = 256 * 1024;
/// Real feeds have one. Thousands of them would make a small feed fill the memory.
const MAX_NAMESPACES: usize = 20;
const MAX_TEXT_CHARS: usize = 220;
const PLANS: [&str; 9] =
    ["free", "go", "plus", "pro", "max", "ultra", "team", "business", "enterprise"];
/// Where vendors announce resets, besides X. A notification that says "claim your reset" would be ideal
/// for phishing, so links to anywhere else are dropped in case a tracker is ever compromised. Only
/// whole host names count, because anyone can publish on sites.google.com or share a page on claude.ai.
const OFFICIAL_SITES: [&str; 11] = [
    "claude.com",
    "www.claude.com",
    "support.claude.com",
    "status.claude.com",
    "anthropic.com",
    "www.anthropic.com",
    "openai.com",
    "help.openai.com",
    "status.openai.com",
    "antigravity.google",
    "www.antigravity.google",
];

pub struct Source {
    pub name: &'static str,
    pub url: &'static str,
    /// Set for trackers that follow one product and so do not label their entries.
    only: Option<Provider>,
}

/// In order of preference: when several trackers report a reset, the first one's text is shown.
pub const SOURCES: [Source; 5] = [
    Source { name: "quotareset.dev", url: "https://quotareset.dev/rss.xml", only: None },
    Source { name: "antireset.au", url: "https://antireset.au/feed.xml", only: None },
    Source { name: "allresets.com", url: "https://allresets.com/feed.xml", only: None },
    Source { name: "si-reset.com", url: "https://si-reset.com/rss.xml", only: None },
    Source {
        name: "claude-resets.com",
        url: "https://claude-resets.com/rss.xml",
        only: Some(Provider::Claude),
    },
];

/// Reads a feed. A page without understandable entries is an error, not "no resets".
pub fn parse(xml: &str, source: &Source) -> Result<Vec<Event>, String> {
    if xml.len() as u64 > MAX_FEED_BYTES || xml.matches("xmlns").count() > MAX_NAMESPACES {
        return Err("the feed is not a normal one".into());
    }
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let mut entries = 0;
    let events: Vec<Event> = doc
        .descendants()
        .filter(|node| matches!(node.tag_name().name(), "item" | "entry"))
        .inspect(|_| entries += 1)
        .filter_map(|node| parse_entry(node, source))
        .collect();
    // An error page or a changed format must not pass for "no resets".
    if entries == 0 {
        return Err("the feed has no entries".into());
    }
    if events.is_empty() {
        return Err("no entry could be understood".into());
    }
    Ok(events)
}

fn parse_entry(entry: roxmltree::Node, source: &Source) -> Option<Event> {
    let text_of = |names: &[&str]| {
        entry
            .children()
            .find(|child| names.contains(&child.tag_name().name()))
            .and_then(|child| child.text())
            .unwrap_or_default()
            .trim()
    };
    let categories: Vec<&str> = entry
        .children()
        .filter(|child| child.tag_name().name() == "category")
        .filter_map(|child| child.attribute("term").or(child.text()))
        .collect();
    let provider = source.only.or_else(|| categories.iter().find_map(|c| provider_from(c)))?;

    let date = text_of(&["pubDate", "published"]);
    let date = DateTime::parse_from_rfc2822(date)
        .or_else(|_| DateTime::parse_from_rfc3339(date))
        .ok()?
        .with_timezone(&Utc);

    let title = text_of(&["title"]);
    // A tracker posts this when a promised time has passed, whether or not the reset has happened.
    // Taking it for the reset would be a false alarm and hide the real one.
    if title.to_lowercase().contains("deadline reached") {
        return None;
    }
    let description = text_of(&["description", "summary"]);
    let link = entry
        .children()
        .find(|child| child.tag_name().name() == "link")
        .and_then(|child| child.attribute("href").or(child.text()))
        .unwrap_or_default();

    let label = format!("{title}\n{}", categories.join("\n")).to_lowercase();
    let says_saved = label.contains("banked") || label.contains("saved reset");
    let is_limit_change = label.contains("policy update") || label.contains("limit change");
    let use_by = use_by(description);
    let kind = if title.to_lowercase().contains("scheduled") {
        Kind::Announced
    } else if is_limit_change {
        Kind::LimitChange
    } else if use_by.is_some() || says_saved || gives_saved_reset(description) {
        Kind::Saved
    } else {
        Kind::Reset
    };
    let usable_until = (kind == Kind::Saved)
        .then(|| {
            description
                .split_once("Usable until: ")
                .and_then(|(_, rest)| rest.split_whitespace().next())
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(|value| value.with_timezone(&Utc))
                .or(use_by.map(|(_, until)| until))
        })
        .flatten();
    let text = tidy(description);
    let raw_scheduled_for = (kind == Kind::Announced)
        .then(|| {
            description
                .split_once("Scheduled for: ")
                .and_then(|(_, rest)| rest.split_whitespace().next())
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(|value| value.with_timezone(&Utc))
        })
        .flatten();
    let (scheduled_for, scheduled_day) = if kind == Kind::Announced {
        resolve_schedule(date, &text, raw_scheduled_for)
    } else {
        (None, None)
    };

    Some(Event {
        provider,
        kind,
        date,
        url: safe_link(link),
        text,
        scope: narrow_scope(description),
        part: part_from(title),
        usable_until,
        scheduled_for,
        scheduled_day,
        deadline_from: None,
        main: None,
        disputed: false,
        source: source.name.into(),
    })
}

/// US Pacific UTC offset under the Energy Policy Act of 2005 DST rules:
/// PDT (UTC-7) from the 2nd Sunday of March at 10:00 UTC until the 1st Sunday of November at 09:00 UTC.
fn pacific_offset(utc: DateTime<Utc>) -> FixedOffset {
    let year = utc.year();
    let nth_sunday = |month: u32, n: u32| -> NaiveDate {
        let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month");
        let offset = (7 - first.weekday().num_days_from_sunday()) % 7;
        NaiveDate::from_ymd_opt(year, month, 1 + offset + (n - 1) * 7).expect("valid Sunday")
    };
    let dst_start = nth_sunday(3, 2).and_hms_opt(10, 0, 0).expect("valid time").and_utc();
    let dst_end = nth_sunday(11, 1).and_hms_opt(9, 0, 0).expect("valid time").and_utc();
    let hours = if utc >= dst_start && utc < dst_end { -7 } else { -8 };
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

fn pacific_date(utc: DateTime<Utc>) -> NaiveDate {
    utc.with_timezone(&pacific_offset(utc)).date_naive()
}

fn pacific_end_of_day(day: NaiveDate) -> DateTime<Utc> {
    let noon_utc = day.and_hms_opt(12, 0, 0).expect("valid noon").and_utc();
    let offset = pacific_offset(noon_utc);
    day.and_hms_opt(23, 59, 59)
        .expect("valid end of day")
        .and_local_timezone(offset)
        .single()
        .expect("fixed offset is unambiguous")
        .with_timezone(&Utc)
}

fn is_pacific_midnight(utc: DateTime<Utc>) -> bool {
    let local = utc.with_timezone(&pacific_offset(utc));
    local.hour() == 0 && local.minute() == 0 && local.second() == 0
}

/// Whether announcement text states a specific clock time (e.g. `4pm`, `4:30 pm`, `16:00`, `noon`).
fn has_clock_time(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches!(word, "noon" | "midnight"))
    {
        return true;
    }
    let bytes = lower.as_bytes();
    for i in 0..bytes.len() {
        if i + 2 <= bytes.len()
            && matches!(&bytes[i..i + 2], b"am" | b"pm")
            && (i + 2 == bytes.len() || !bytes[i + 2].is_ascii_alphanumeric())
        {
            let mut prev = i;
            while prev > 0 && bytes[prev - 1].is_ascii_whitespace() {
                prev -= 1;
            }
            if prev > 0 && bytes[prev - 1].is_ascii_digit() {
                return true;
            }
        }
        if bytes[i] == b':' && i > 0 && i + 2 < bytes.len() {
            let right_digits = bytes[i + 1].is_ascii_digit() && bytes[i + 2].is_ascii_digit();
            let right_end =
                i + 3 == bytes.len() || (!bytes[i + 3].is_ascii_digit() && bytes[i + 3] != b':');
            let mut left = i;
            while left > 0 && bytes[left - 1].is_ascii_digit() {
                left -= 1;
            }
            let left_len = i - left;
            let left_end = left == 0 || bytes[left - 1] != b':';
            if right_digits && right_end && (1..=2).contains(&left_len) && left_end {
                return true;
            }
        }
    }
    false
}

fn relative_day_offset(text: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    let mut saw_today = false;
    for word in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if word == "tomorrow" {
            return Some(1);
        }
        if matches!(word, "today" | "tonight") {
            saw_today = true;
        }
    }
    saw_today.then_some(0)
}

fn resolve_schedule(
    post_date: DateTime<Utc>,
    text: &str,
    tracker_time: Option<DateTime<Utc>>,
) -> (Option<DateTime<Utc>>, Option<NaiveDate>) {
    let post_day = pacific_date(post_date);
    let expected_day =
        relative_day_offset(text).and_then(|d| post_day.checked_add_signed(Duration::days(d)));
    if !has_clock_time(text) {
        if let Some(day) = expected_day {
            return (Some(pacific_end_of_day(day)), Some(day));
        }
        if let Some(when) = tracker_time
            && is_pacific_midnight(when)
            && let Some(day) = pacific_date(when).pred_opt()
        {
            return (Some(pacific_end_of_day(day)), Some(day));
        }
        return (tracker_time, None);
    }
    if let Some(mut when) = tracker_time {
        if let Some(day) = expected_day {
            let delta = (day - pacific_date(when)).num_days();
            if delta.abs() == 1 {
                when += Duration::days(delta);
            }
        }
        (Some(when), None)
    } else if let Some(day) = expected_day {
        (Some(pacific_end_of_day(day)), Some(day))
    } else {
        (None, None)
    }
}

/// Whether a post gives "a banked reset". Several "banked resets" are those that people already have, as
/// in "a hard reset given some users had stacked up to three banked resets already" (June 28, 2026).
fn gives_saved_reset(text: &str) -> bool {
    let text = text.to_lowercase();
    let mut rest = ["banked reset", "saved reset"].iter().flat_map(|name| text.split(name).skip(1));
    rest.any(|rest| !rest.starts_with('s'))
}

/// "Fable" from a title like "Claude Code banked Fable-only reset". A plan is not a part of the limits.
fn part_from(title: &str) -> Option<String> {
    let part = title.split_whitespace().find_map(|word| word.strip_suffix("-only"))?;
    let word = (2..=20).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric());
    (word && !PLANS.contains(&part.to_lowercase().as_str())).then(|| part.to_owned())
}

/// Entries about products this app does not cover (Grok, Muse, ...) give `None`.
fn provider_from(category: &str) -> Option<Provider> {
    let category = category.to_lowercase();
    let mentions = |names: &[&str]| names.iter().any(|name| category.contains(name));
    if mentions(&["claude", "anthropic"]) {
        Some(Provider::Claude)
    } else if mentions(&["codex", "openai"]) {
        Some(Provider::Codex)
    } else if mentions(&["antigravity", "gemini", "google"]) {
        Some(Provider::Antigravity)
    } else {
        None
    }
}

/// The deadline that antireset.au adds behind the announcement ("... Use by 2026-12-25 07:59 UTC."),
/// and the text before it.
fn use_by(description: &str) -> Option<(&str, DateTime<Utc>)> {
    let (text, rest) = description.trim_end_matches(['.', ' ']).rsplit_once("Use by ")?;
    let until = NaiveDateTime::parse_from_str(rest, "%Y-%m-%d %H:%M UTC").ok()?;
    Some((text, until.and_utc()))
}

fn safe_link(link: &str) -> Option<String> {
    let link = link.trim();
    let (host, path) = link.strip_prefix("https://")?.split_once('/')?;
    let host = host.to_ascii_lowercase();
    if host == "x.com" || host == "twitter.com" {
        // Only posts: X also has pages that ask for access to the reader's account.
        let (name, rest) = path.split_once("/status/")?;
        let id = rest.split(['/', '?', '#']).next()?;
        let post = (1..=15).contains(&name.len())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && (1..=20).contains(&id.len())
            && id.chars().all(|c| c.is_ascii_digit());
        return post.then(|| format!("https://x.com/{name}/status/{id}"));
    }
    // A bare home page does not identify a reset, so there must be a path.
    let clean = !path.is_empty()
        && link.len() <= 500
        && link
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`'));
    (clean && OFFICIAL_SITES.contains(&host.as_str())).then(|| link.to_owned())
}

/// The plans a reset is limited to, or `None` when it is for everyone or the tracker does not say.
fn narrow_scope(description: &str) -> Option<String> {
    let (_, rest) = description.split_once("Scope: ")?;
    let scope = visible(rest.split(" · ").next()?.split([']', '\n', '(']).next()?);
    let scope = scope.trim();
    let lower = scope.to_lowercase();
    let mut words = lower.split(|c: char| !c.is_alphanumeric());
    let names_a_plan = words.any(|word| PLANS.contains(&word));
    let for_everyone = ["antigravity", "claude", "claude code", "codex"]
        .contains(&lower.trim_end_matches(" users"))
        || lower.split_whitespace().any(|word| word == "all")
        || ["every", "not stated", "global", "subset", "work and codex", "codex and chatgpt"]
            .iter()
            .any(|general| lower.contains(general));
    // "all Plus and Pro users" is a limit, "all users" is not.
    let scope = scope.strip_prefix("all ").unwrap_or(scope);
    let shown = (names_a_plan || !for_everyone)
        && (2..=60).contains(&scope.chars().count())
        && !scope.contains("://");
    shown.then(|| scope.to_owned())
}

/// Leaves out characters that cannot be seen or that turn the text around. They have no place in an
/// announcement, but could make one look like something else.
fn visible(text: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}' | '\u{200c}' | '\u{200e}' | '\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    text.chars().filter(|c| !hidden(*c)).collect()
}

/// Drops the labels trackers add around the announcement, links and extra whitespace.
fn tidy(description: &str) -> String {
    let mut text = use_by(description).map_or(description, |(text, _)| text);
    if let Some((label, rest)) = text.strip_prefix('[').and_then(|t| t.split_once("] "))
        && label.contains(" · ")
    {
        text = rest;
    }
    for marker in [
        "\n\nScope: ",
        "\n\nSource: ",
        " | Models: ",
        " | Plans: ",
        " | Trigger: ",
        " | Note: ",
        " | Aggregated via ",
    ] {
        text = text.split(marker).next().unwrap_or(text);
    }
    let text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let text = visible(&text);
    let words: Vec<&str> = text.split_whitespace().filter(|word| !word.contains("://")).collect();
    let text = words.join(" ");
    shorten(&text, MAX_TEXT_CHARS)
}

/// Cuts at the end of a word.
pub(crate) fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max - 1).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(whole_words, _)| whole_words);
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>T</title>
      <item><title>Claude Banked Reset</title><link>https://support.claude.com/articles/1-holiday</link>
        <category>Claude Code</category><pubDate>Mon, 21 Dec 2026 19:00:00 GMT</pubDate>
        <description>One reset to use &amp;amp; keep.

It clears usage.

Scope: Pro, Max · Usable until: 2026-12-25T07:59:00.000Z · Source: @someone</description></item>
      <item><title>Codex Scheduled Reset</title><link>https://x.com/a/status/100</link>
        <category>OpenAI Codex</category><pubDate>Sat, 19 Dec 2026 05:41:43 GMT</pubDate>
        <description>Landing tomorrow. https://t.co/abc | Aggregated via elsewhere</description></item>
      <item><title>Grok Full Reset</title><link>https://x.com/b/status/5</link>
        <category>Grok Bot / Build</category><pubDate>Sat, 19 Dec 2026 05:41:43 GMT</pubDate></item>
      <item><title>Gemini Full Reset</title><link>javascript:alert(1)</link>
        <category>Gemini / Antigravity</category><pubDate>Sat, 05 Dec 2026 22:05:13 GMT</pubDate>
        <description>[Google Gemini · Quota Reset · Scope: all] For everyone!</description></item>
    </channel></rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry>
      <title>Claude Usage Limit Reset (Pro+Max)</title><published>2026-11-10T21:59:00.000Z</published>
      <link rel="alternate" href="https://x.com/a/status/100"/><category term="CLAUDE" label="Claude"/>
      <summary type="text">One free full reset. Use by 2026-12-10 22:00 UTC.</summary></entry><entry>
      <title>Codex reset deadline reached</title><published>2026-12-20T00:00:07.428Z</published>
      <link rel="alternate" href="https://x.com/a/status/200"/><category term="CODEX" label="Codex"/>
      <summary type="text">Reset landing tomorrow.</summary></entry></feed>"#;

    #[test]
    fn reads_rss() {
        let events = parse(RSS, &SOURCES[0]).unwrap();
        assert_eq!(events.len(), 3, "the Grok entry is skipped");

        assert_eq!(events[0].provider, Provider::Claude);
        assert_eq!(events[0].kind, Kind::Saved);
        assert_eq!(events[0].text, "One reset to use & keep. It clears usage.");
        assert_eq!(events[0].usable_until, Some("2026-12-25T07:59:00Z".parse().unwrap()));
        assert_eq!(events[0].url.as_deref(), Some("https://support.claude.com/articles/1-holiday"));
        assert_eq!(events[0].scope.as_deref(), Some("Pro, Max"));

        assert_eq!(events[1].kind, Kind::Announced);
        assert_eq!(events[1].text, "Landing tomorrow.");
        assert_eq!(events[1].scheduled_day, NaiveDate::from_ymd_opt(2026, 12, 19));
        assert_eq!(events[1].scheduled_for, Some("2026-12-20T07:59:59Z".parse().unwrap()));

        assert_eq!(events[2].provider, Provider::Antigravity);
        assert_eq!(events[2].kind, Kind::Reset);
        assert_eq!(events[2].scheduled_for, None);
        assert_eq!(events[2].scheduled_day, None);
        assert_eq!(events[2].text, "For everyone!");
        assert_eq!(events[2].url, None, "unsafe link is dropped");
        assert_eq!(events[2].scope, None);
    }

    #[test]
    fn reads_limit_change_and_policy_update_items() {
        let xml = r#"<rss><channel>
          <item><title>Claude Code limit change — paid plans</title>
            <link>https://x.com/claudeai/status/2135101202266481127</link>
            <pubDate>Mon, 21 Dec 2026 19:52:49 GMT</pubDate>
            <category>Limit change</category>
            <description>Raised usage up to 2x for the holidays. Use by 2027-01-04 00:00 UTC.</description></item>
          <item><title>Anthropic Claude: Policy Update (2026-12-21)</title>
            <link>https://x.com/claudeai/status/2135101202266481127</link>
            <pubDate>Mon, 21 Dec 2026 19:52:49 GMT</pubDate>
            <category>Claude</category>
            <description>[Anthropic Claude · Policy Update · Scope: paid plans] Raised usage up to 2x for the holidays. Scheduled for: 2027-01-04T00:00:00Z</description></item>
        </channel></rss>"#;
        let from_claude = parse(xml, &SOURCES[4]).unwrap();
        assert_eq!(from_claude[0].kind, Kind::LimitChange);
        assert_eq!(from_claude[0].usable_until, None);
        assert_eq!(from_claude[0].scheduled_for, None);
        assert_eq!(from_claude[1].kind, Kind::LimitChange);
        assert_eq!(from_claude[1].usable_until, None);
        assert_eq!(from_claude[1].scheduled_for, None);
    }

    #[test]
    fn reads_scheduled_for_only_on_announcements() {
        let xml = r#"<rss><channel>
          <item><title>Codex Scheduled Reset</title><category>OpenAI Codex</category>
            <link>https://x.com/thsottiaux/status/2136595292728484104</link>
            <pubDate>Fri, 25 Dec 2026 22:49:48 GMT</pubDate>
            <description>Mostly propagated. Second reset landing tomorrow by 4pm PST. Scope: all · Scheduled for: 2026-12-27T00:00:00.000Z · Source: @thsottiaux</description></item>
          <item><title>Codex Full Reset</title><category>OpenAI Codex</category>
            <link>https://x.com/thsottiaux/status/2136595292728484104</link>
            <pubDate>Fri, 25 Dec 2026 22:49:48 GMT</pubDate>
            <description>Scheduled for: 2026-12-27T00:00:00.000Z</description></item>
        </channel></rss>"#;
        let events = parse(xml, &SOURCES[0]).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, Kind::Announced);
        assert_eq!(events[0].scheduled_for, Some("2026-12-27T00:00:00Z".parse().unwrap()));
        assert_eq!(events[1].kind, Kind::Reset);
        assert_eq!(events[1].scheduled_for, None);
    }

    #[test]
    fn reads_atom() {
        let events = parse(ATOM, &SOURCES[1]).unwrap();
        assert_eq!(events.len(), 1, "a passed deadline is not a reset");
        assert_eq!(events[0].provider, Provider::Claude);
        assert_eq!(events[0].kind, Kind::Saved);
        assert_eq!(events[0].usable_until, Some("2026-12-10T22:00:00Z".parse().unwrap()));
        assert_eq!(events[0].text, "One free full reset.");
        assert_eq!(events[0].url.as_deref(), Some("https://x.com/a/status/100"));
    }

    #[test]
    fn a_deadline_in_words_is_left_alone() {
        for text in
            ["Use by December 10.", "Use by 2026-12-10", "Use by 2026-12-10 22:00 UTC or so"]
        {
            assert_eq!(use_by(text), None, "{text}");
            assert_eq!(tidy(text), text);
        }
    }

    #[test]
    fn only_real_limits_count_as_scope() {
        for general in [
            "antigravity",
            "Codex users (once)",
            "all paid plans",
            "everyone's accounts",
            "all paid users of Codex and ChatGPT Work",
            "subset",
            "not stated",
            "https://claude-free.example/claim",
        ] {
            assert_eq!(
                narrow_scope(&format!("Reset. Scope: {general} · Source: @a")),
                None,
                "{general}"
            );
        }
        assert_eq!(
            narrow_scope("[Codex · Scope: Claude Max plans] Hi").as_deref(),
            Some("Claude Max plans")
        );
        assert_eq!(
            narrow_scope("Hi\n\nScope: all Plus, Pro and Business users · Source: @a").as_deref(),
            Some("Plus, Pro and Business users")
        );
    }

    #[test]
    fn a_reset_of_a_part_of_the_limits_says_so() {
        let part = |title: &str| part_from(title);
        let title = "Claude Code banked Fable-only reset — Eligible Fable plans";
        assert_eq!(part(title).as_deref(), Some("Fable"));
        for whole in ["Claude Code reset — Max plans only", "Max-only reset", "-only", "<b>-only"]
        {
            assert_eq!(part(whole), None, "{whole}");
        }
        let xml = format!(
            "<rss><channel><item><title>{title}</title><category>Banked Fable-only reset</category>\
             <pubDate>Mon, 09 Nov 2026 19:21:45 GMT</pubDate></item></channel></rss>"
        );
        let event = parse(&xml, &SOURCES[4]).unwrap().remove(0);
        assert_eq!(event.headline(), "Claude Code: saved Fable reset available");
    }

    #[test]
    fn a_reset_that_mentions_saved_ones_is_not_one() {
        let kind = |title: &str, text: &str| {
            let entry = format!(
                "<rss><channel><item><title>{title}</title><category>OpenAI Codex</category>\
                 <pubDate>Sun, 28 Jun 2026 23:54:07 GMT</pubDate>\
                 <description>{text}</description></item></channel></rss>"
            );
            parse(&entry, &SOURCES[0]).unwrap()[0].kind
        };
        let given = "A hard reset given some users had stacked up to three banked resets already.";
        assert_eq!(kind("Codex Full Reset", given), Kind::Reset);
        assert_eq!(kind("Codex Full Reset", "We have added a banked reset for all."), Kind::Saved);
        assert_eq!(kind("Codex Banked Reset", "Two banked resets for everyone!"), Kind::Saved);
    }

    #[test]
    fn single_product_feeds_need_no_category() {
        let xml = "<rss><channel><item><title>Reset</title><category>Reset</category>\
                   <pubDate>Mon, 21 Dec 2026 19:00:00 GMT</pubDate></item></channel></rss>";
        assert_eq!(parse(xml, &SOURCES[4]).unwrap()[0].provider, Provider::Claude);
        assert!(parse(xml, &SOURCES[0]).is_err());
    }

    #[test]
    fn pages_that_are_not_feeds_are_errors() {
        assert!(parse("<html><body>Down for maintenance</body></html>", &SOURCES[0]).is_err());
        assert!(parse("not xml", &SOURCES[0]).is_err());
        assert!(parse("<rss><channel/></rss>", &SOURCES[0]).is_err());
    }

    #[test]
    fn links() {
        for good in [
            "https://x.com/a_1/status/1",
            "https://support.claude.com/en/articles/1",
            "https://openai.com/devday/2026/",
        ] {
            assert_eq!(safe_link(good).as_deref(), Some(good));
        }
        for same in ["https://twitter.com/a/status/1?s=20", " https://X.com/a/status/1/photo/1 "] {
            assert_eq!(safe_link(same).as_deref(), Some("https://x.com/a/status/1"));
        }
        for bad in [
            "http://x.com/a/status/1",
            "file:///C:/x.exe",
            "https://",
            "https://x.com",
            "https://x.com/",
            "https://x.com/a",
            "https://x.com/a/status/",
            "https://x.com/a/status/1b",
            "https://x.com/i/oauth2/authorize?client_id=1&x=/status/1",
            "https://openai.com",
            "https://openai.com/",
            "https://openai.com/a b",
            "https://openai.com/\"><script>",
            "ms-settings:privacy",
            "",
            "https://claude-reset.example/claim",
            "https://notx.com/a/status/1",
            "https://x.com.evil.example/a/status/1",
            "https://x.com@evil.example/a/status/1",
            "https://openai.com@evil.example/a",
            "https://openai.com:8443/a",
            "https://evil.example/openai.com/a",
            // Anyone can publish here, and some of these send the reader on to any other website.
            "https://sites.google.com/view/claim",
            "https://translate.google.com/translate?u=https://evil.example/",
            "https://www.google.com/url?q=https://evil.example/",
            "https://claude.ai/public/artifacts/1",
            "https://chatgpt.com/share/1",
        ] {
            assert_eq!(safe_link(bad), None, "{bad}");
        }
    }

    #[test]
    fn hidden_characters_are_removed() {
        let text = "go\u{200b} \u{202e}moc.live\u{202c} 👩\u{200d}💻 now\u{feff}";
        assert_eq!(tidy(text), "go moc.live 👩\u{200d}💻 now");
        assert_eq!(narrow_scope("Scope: \u{202e}Max\u{ad} plans").as_deref(), Some("Max plans"));
    }

    #[test]
    fn long_text_is_cut_at_a_word() {
        let text = tidy(&"überraschung ".repeat(60));
        assert!(text.chars().count() <= MAX_TEXT_CHARS);
        assert!(text.ends_with("überraschung…"));
    }

    /// Connections break anywhere and trackers have bugs. Nothing they send may crash the app.
    #[test]
    fn damaged_feeds_never_crash() {
        for feed in [RSS, ATOM] {
            for (at, _) in feed.char_indices() {
                let _ = parse(&feed[..at], &SOURCES[0]);
                let _ = parse(&feed[at..], &SOURCES[0]);
                for junk in ["<", "&", "]]>", "\u{0}", "é", "Scope: ", "Usable until: ", "[ · ] "]
                {
                    let _ = parse(&format!("{}{junk}{}", &feed[..at], &feed[at..]), &SOURCES[0]);
                }
            }
        }
    }

    #[test]
    fn entity_bombs_are_refused() {
        let bomb = r#"<!DOCTYPE r [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;">]>
            <rss><channel><item><title>&b;</title></item></channel></rss>"#;
        assert!(parse(bomb, &SOURCES[0]).is_err());
    }

    #[test]
    fn a_large_feed_is_handled_quickly_and_a_huge_one_refused() {
        let item = "<item><title>Codex Full Reset</title><category>Codex</category>\
                    <pubDate>Mon, 21 Dec 2026 19:00:00 GMT</pubDate></item>";
        let feed = |items| format!("<rss><channel>{}</channel></rss>", item.repeat(items));
        assert!(parse(&feed(3000), &SOURCES[0]).is_err());
        let start = std::time::Instant::now();
        let events = parse(&feed(1800), &SOURCES[0]).unwrap();
        let mut state = crate::model::State { initialized: true, ..Default::default() };
        let now = "2026-12-21T20:00:00Z".parse().unwrap();
        assert_eq!(state.absorb(events, now).len(), 1);
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn namespace_bombs_are_refused() {
        let names: String = (0..5000).map(|n| format!(" xmlns:a{n}='b'")).collect();
        let feed = format!("<rss{names}><channel>{}</channel></rss>", "<a/>".repeat(20_000));
        assert!((feed.len() as u64) < MAX_FEED_BYTES);
        assert!(parse(&feed, &SOURCES[0]).is_err());
    }

    #[test]
    fn tomorrow_without_clock_time_uses_pacific_day_not_midnight_next_day() {
        let xml = r#"<rss><channel><item>
          <title>Codex Scheduled Reset</title><category>OpenAI Codex</category>
          <link>https://x.com/thsottiaux/status/2137714741552595054</link>
          <pubDate>Tue, 29 Dec 2026 00:58:05 GMT</pubDate>
          <description>@mgeorgi We will reset again tomorrow Scope: all · Scheduled for: 2026-12-30T08:00:00.000Z · Source: @thsottiaux</description>
        </item></channel></rss>"#;
        let event = parse(xml, &SOURCES[0]).unwrap().remove(0);
        assert_eq!(event.scheduled_day, NaiveDate::from_ymd_opt(2026, 12, 29));
        assert_eq!(event.scheduled_for, Some("2026-12-30T07:59:59Z".parse().unwrap()));
    }

    #[test]
    fn tomorrow_by_eod_dec_2_resolves_to_dec_2() {
        let xml = r#"<rss><channel><item>
          <title>Codex Scheduled Reset</title><category>OpenAI Codex</category>
          <link>https://x.com/thsottiaux/status/2127987172976529572</link>
          <pubDate>Wed, 02 Dec 2026 04:44:12 GMT</pubDate>
          <description>Tomorrow, we reset again and ship something nice by EOD Scope: all · Scheduled for: 2026-12-03T08:00:00.000Z · Source: @thsottiaux</description>
        </item></channel></rss>"#;
        let event = parse(xml, &SOURCES[0]).unwrap().remove(0);
        assert_eq!(event.scheduled_day, NaiveDate::from_ymd_opt(2026, 12, 2));
        assert_eq!(event.scheduled_for, Some("2026-12-03T07:59:59Z".parse().unwrap()));
    }

    #[test]
    fn explicit_clock_time_keeps_exact_timestamp_and_fixes_utc_day_bug() {
        let post_date: DateTime<Utc> = "2026-12-29T00:58:05Z".parse().unwrap();
        let buggy: DateTime<Utc> = "2026-12-31T00:00:00Z".parse().unwrap();
        let (when, day) = resolve_schedule(post_date, "Tomorrow by 4pm PST", Some(buggy));
        assert_eq!(when, Some("2026-12-30T00:00:00Z".parse().unwrap()));
        assert_eq!(day, None);

        let dec25_post: DateTime<Utc> = "2026-12-25T22:49:48Z".parse().unwrap();
        let dec26_4pm: DateTime<Utc> = "2026-12-27T00:00:00Z".parse().unwrap();
        let (when, day) = resolve_schedule(
            dec25_post,
            "Mostly propagated. Second reset landing tomorrow by 4pm PST.",
            Some(dec26_4pm),
        );
        assert_eq!(when, Some(dec26_4pm));
        assert_eq!(day, None);

        assert!(!has_clock_time("Great team effort, I am shipping tomorrow"));
        assert!(!has_clock_time("No spam please"));
        assert!(has_clock_time("Reset by 4:30 pm PST"));
        assert!(has_clock_time("Reset at 16:00 UTC"));
        assert!(has_clock_time("Reset by noon today"));
    }

    #[test]
    fn pacific_dst_boundaries() {
        let pst = FixedOffset::east_opt(-8 * 3600).unwrap();
        let pdt = FixedOffset::east_opt(-7 * 3600).unwrap();
        assert_eq!(pacific_offset("2026-03-08T09:59:59Z".parse().unwrap()), pst);
        assert_eq!(pacific_offset("2026-03-08T10:00:00Z".parse().unwrap()), pdt);
        assert_eq!(pacific_offset("2026-11-01T08:59:59Z".parse().unwrap()), pdt);
        assert_eq!(pacific_offset("2026-11-01T09:00:00Z".parse().unwrap()), pst);
        assert_eq!(
            pacific_end_of_day(NaiveDate::from_ymd_opt(2026, 7, 4).unwrap()),
            "2026-07-05T06:59:59Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(
            pacific_end_of_day(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap()),
            "2026-12-30T07:59:59Z".parse::<DateTime<Utc>>().unwrap()
        );
    }
}
