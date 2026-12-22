//! Fetches the public RSS and Atom feeds of the reset trackers and turns them into events.

use crate::model::{Event, Kind, Provider};
use chrono::{DateTime, Utc};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const MAX_FEED_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 220;
/// Where official announcements appear. A notification that says "claim your reset" would be ideal
/// for phishing, so links to anywhere else are dropped in case a tracker is ever compromised.
const TRUSTED_SITES: [&str; 9] = [
    "x.com",
    "twitter.com",
    "claude.com",
    "claude.ai",
    "anthropic.com",
    "openai.com",
    "chatgpt.com",
    "google.com",
    "antigravity.google",
];

pub struct Source {
    pub name: &'static str,
    url: &'static str,
    /// Set for trackers that follow one product and so do not label their entries.
    only: Option<Provider>,
}

/// In order of preference: when several trackers report a reset, the first one's text is shown.
pub const SOURCES: [Source; 5] = [
    Source { name: "quotareset.dev", url: "https://quotareset.dev/rss.xml", only: None },
    Source { name: "antireset.au", url: "https://antireset.au/feed.xml", only: None },
    Source { name: "allresets.com", url: "https://allresets.com/feed.xml", only: None },
    Source { name: "si-reset.com", url: "https://si-reset.com/rss/resets.xml", only: None },
    Source {
        name: "claude-resets.com",
        url: "https://claude-resets.com/rss/resets.xml",
        only: Some(Provider::Claude),
    },
];

pub type SourceResult = (&'static str, Result<Vec<Event>, String>);

/// Fetches every source at once. One failing tracker does not affect the others.
pub fn fetch_all() -> Vec<SourceResult> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .https_only(true)
        .user_agent(concat!("reset-bell/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    std::thread::scope(|scope| {
        let running: Vec<_> = SOURCES
            .iter()
            .map(|source| (source.name, scope.spawn(|| fetch(&agent, source))))
            .collect();
        running
            .into_iter()
            .map(|(name, thread)| (name, thread.join().unwrap_or_else(|_| Err("crashed".into()))))
            .collect()
    })
}

fn fetch(agent: &ureq::Agent, source: &Source) -> Result<Vec<Event>, String> {
    let mut response = agent.get(source.url).call().map_err(|e| e.to_string())?;
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_FEED_BYTES)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse(&body, source)
}

fn parse(xml: &str, source: &Source) -> Result<Vec<Event>, String> {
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
    let description = text_of(&["description", "summary"]);
    let link = entry
        .children()
        .find(|child| child.tag_name().name() == "link")
        .and_then(|child| child.attribute("href").or(child.text()))
        .unwrap_or_default();

    let all = format!("{title}\n{}\n{description}", categories.join("\n")).to_lowercase();
    let kind = if title.to_lowercase().contains("scheduled") {
        Kind::Announced
    } else if all.contains("banked") || all.contains("saved reset") {
        Kind::Saved
    } else {
        Kind::Reset
    };
    let usable_until = description
        .split_once("Usable until: ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc));

    Some(Event {
        provider,
        kind,
        date,
        url: safe_link(link),
        text: tidy(description),
        scope: narrow_scope(description),
        usable_until,
        source: source.name.into(),
    })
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

fn safe_link(link: &str) -> Option<String> {
    let link = link.trim();
    // A bare home page does not identify a reset, so there must be a path.
    let (host, path) = link.strip_prefix("https://")?.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let trusted = TRUSTED_SITES.iter().any(|site| {
        host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    });
    let clean = link.len() <= 500
        && link
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`'))
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    (trusted && clean && !path.is_empty()).then(|| link.to_owned())
}

/// The plans a reset is limited to, or `None` when it is for everyone or the tracker does not say.
fn narrow_scope(description: &str) -> Option<String> {
    let (_, rest) = description.split_once("Scope: ")?;
    let scope = rest.split(" · ").next()?.split([']', '\n', '(']).next()?.trim();
    let lower = scope.to_lowercase();
    let for_everyone = lower.split_whitespace().any(|word| word == "all")
        || ["every", "not stated", "global", "subset", "work and codex", "codex and chatgpt"]
            .iter()
            .any(|general| lower.contains(general));
    (!for_everyone && (2..=60).contains(&scope.chars().count())).then(|| scope.to_owned())
}

/// Drops the labels trackers add around the announcement, links and extra whitespace.
fn tidy(description: &str) -> String {
    let mut text = description;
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
    let words: Vec<&str> = text.split_whitespace().filter(|word| !word.contains("://")).collect();
    let text = words.join(" ");
    if text.chars().count() <= MAX_TEXT_CHARS {
        return text;
    }
    let cut: String = text.chars().take(MAX_TEXT_CHARS - 1).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{cut}…")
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
      <title>Codex reset deadline reached</title><published>2026-12-20T00:00:07.428Z</published>
      <link rel="alternate" href="https://x.com/a/status/100"/><category term="CODEX" label="Codex"/>
      <summary type="text">Reset landing.</summary></entry></feed>"#;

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

        assert_eq!(events[2].provider, Provider::Antigravity);
        assert_eq!(events[2].kind, Kind::Reset);
        assert_eq!(events[2].text, "For everyone!");
        assert_eq!(events[2].url, None, "unsafe link is dropped");
        assert_eq!(events[2].scope, None);
    }

    #[test]
    fn reads_atom() {
        let events = parse(ATOM, &SOURCES[1]).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].provider, Provider::Codex);
        assert_eq!(events[0].kind, Kind::Reset);
        assert_eq!(events[0].url.as_deref(), Some("https://x.com/a/status/100"));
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
        for good in ["https://x.com/a/status/1", "https://support.claude.com/en/articles/1"] {
            assert!(safe_link(good).is_some(), "{good}");
        }
        for bad in [
            "http://x.com/a",
            "file:///C:/x.exe",
            "https://",
            "https://x.com",
            "https://x.com/",
            "https://x.com/a b",
            "https://x.com/\"><script>",
            "ms-settings:privacy",
            "",
            "https://claude-reset.example/claim",
            "https://notx.com/a",
            "https://x.com.evil.example/a",
            "https://x.com@evil.example/a",
            "https://x.com:8443/a",
            "https://evil.example/x.com/a",
        ] {
            assert_eq!(safe_link(bad), None, "{bad}");
        }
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
    fn a_huge_feed_is_handled_quickly() {
        let item = "<item><title>Codex Full Reset</title><category>Codex</category>\
                    <pubDate>Mon, 21 Dec 2026 19:00:00 GMT</pubDate></item>";
        let feed = format!("<rss><channel>{}</channel></rss>", item.repeat(12_000));
        let start = std::time::Instant::now();
        let events = parse(&feed, &SOURCES[0]).unwrap();
        let mut state = crate::model::State { initialized: true, ..Default::default() };
        let now = "2026-12-21T20:00:00Z".parse().unwrap();
        assert_eq!(state.absorb(events, now).len(), 1);
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    }
}
