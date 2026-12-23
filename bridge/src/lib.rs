//! Lets the iPhone and Android apps use the shared core. Text goes in and out as JSON.

#[cfg(target_os = "android")]
mod android;

use chrono::{DateTime, Utc};
use reset_bell_core::feeds::{self, SOURCES};
use reset_bell_core::messages;
use reset_bell_core::model::{Kind, Settings, State};
use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString, c_char};

#[derive(Deserialize)]
struct Input {
    /// The `state` of the previous output, or nothing on the first run.
    state: Option<String>,
    settings: Settings,
    /// Feed contents in the order of `reset_bell_sources`; `null` for those that failed.
    feeds: Vec<Option<String>>,
    /// Seconds since 1970.
    now: i64,
}

#[derive(Serialize)]
struct Output {
    state: String,
    working: usize,
    total: usize,
    notification: Option<Notification>,
    /// Newest first.
    events: Vec<EventView>,
}

#[derive(Serialize)]
struct Notification {
    title: String,
    body: String,
    footer: String,
    url: Option<String>,
    tag: &'static str,
}

#[derive(Serialize)]
struct EventView {
    provider: String,
    kind: Kind,
    headline: String,
    text: String,
    scope: Option<String>,
    part: Option<String>,
    source: String,
    url: Option<String>,
    date: i64,
    usable_until: Option<i64>,
    /// `usable_until` may not hold for all plans.
    some_plans: bool,
    /// Only for a saved reset: until when to show it as one that the user may still have.
    listed_until: Option<i64>,
}

fn process(input: &str) -> Result<String, String> {
    let input: Input = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let now: DateTime<Utc> = DateTime::from_timestamp(input.now, 0).ok_or("bad time")?;
    // Damaged data only costs the history, which the next check restores.
    let mut state: State =
        input.state.and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    state.settings = input.settings;

    let mut working = 0;
    let mut found = Vec::new();
    for (source, body) in SOURCES.iter().zip(&input.feeds) {
        if let Some(Ok(events)) = body.as_ref().map(|body| feeds::parse(body, source)) {
            working += 1;
            found.extend(events);
        }
    }
    let news = if working > 0 {
        state.last_success = Some(now);
        state.absorb(found, now)
    } else {
        Vec::new()
    };
    let output = Output {
        working,
        total: SOURCES.len(),
        notification: messages::news(&news, now).map(|toast| Notification {
            title: toast.title,
            body: toast.body,
            footer: toast.footer,
            url: toast.url,
            tag: toast.tag,
        }),
        events: state
            .events
            .iter()
            .map(|event| EventView {
                provider: event.provider.name().into(),
                kind: event.kind,
                headline: event.headline(),
                text: event.text.clone(),
                scope: event.scope.clone(),
                part: event.part.clone(),
                source: event.source.clone(),
                url: event.url.clone(),
                date: event.date.timestamp(),
                usable_until: event.open_deadline(now).map(|until| until.timestamp()),
                some_plans: event.some_plans(),
                listed_until: event.listed_until().map(|until| until.timestamp()),
            })
            .collect(),
        state: serde_json::to_string(&state).map_err(|e| e.to_string())?,
    };
    serde_json::to_string(&output).map_err(|e| e.to_string())
}

fn sources() -> String {
    let urls: Vec<&str> = SOURCES.iter().map(|source| source.url).collect();
    serde_json::to_string(&urls).unwrap_or_default()
}

fn to_c(text: String) -> *mut c_char {
    // JSON escapes null characters, so this cannot fail; an empty string is a safe answer anyway.
    CString::new(text).unwrap_or_default().into_raw()
}

/// The feed addresses as a JSON array. Free the result with `reset_bell_free`.
#[unsafe(no_mangle)]
pub extern "C" fn reset_bell_sources() -> *mut c_char {
    to_c(sources())
}

/// Takes `Input` and gives `Output`, or null on failure. Free the result with `reset_bell_free`.
///
/// # Safety
/// `input` must be null or a null-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn reset_bell_process(input: *const c_char) -> *mut c_char {
    if input.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: guaranteed by the caller.
    let input = unsafe { CStr::from_ptr(input) }.to_string_lossy();
    // A panic must not cross into Swift.
    match std::panic::catch_unwind(|| process(&input)) {
        Ok(Ok(output)) => to_c(output),
        _ => std::ptr::null_mut(),
    }
}

/// # Safety
/// `text` must be null or come from this library, and must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn reset_bell_free(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: guaranteed by the caller.
        drop(unsafe { CString::from_raw(text) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn feed(id: u32, date: &str) -> String {
        format!(
            "<rss><channel><item><title>Codex Full Reset</title><category>OpenAI Codex</category>\
             <link>https://x.com/a/status/{id}</link><pubDate>{date}</pubDate>\
             <description>Enjoy.</description></item></channel></rss>"
        )
    }

    fn call(input: &Value) -> Option<Value> {
        let input = CString::new(input.to_string()).unwrap();
        // SAFETY: a valid string, and the result is freed once.
        unsafe {
            let output = reset_bell_process(input.as_ptr());
            if output.is_null() {
                return None;
            }
            let value = serde_json::from_slice(CStr::from_ptr(output).to_bytes()).unwrap();
            reset_bell_free(output);
            Some(value)
        }
    }

    #[test]
    fn a_new_reset_between_two_checks_is_notified_once() {
        let first = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT");
        let second = feed(2, "Mon, 21 Dec 2026 12:00:00 GMT");
        let now = 1_797_854_400 + 600; // 21 December 2026, 12:10 UTC
        let mut input =
            json!({ "state": null, "settings": {}, "feeds": [first, null], "now": now });
        let one = call(&input).unwrap();
        assert_eq!(one["notification"], Value::Null, "the first run is silent");
        assert_eq!((one["working"].as_u64(), one["total"].as_u64()), (Some(1), Some(5)));

        input["state"] = one["state"].clone();
        input["feeds"] = json!([second]);
        let two = call(&input).unwrap();
        assert_eq!(two["notification"]["title"], "Codex limits reset");
        assert_eq!(two["events"].as_array().unwrap().len(), 2);

        input["state"] = two["state"].clone();
        assert_eq!(call(&input).unwrap()["notification"], Value::Null);
    }

    #[test]
    fn the_apps_learn_how_long_to_list_a_saved_reset() {
        let feed = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT").replace("Full", "Banked Astra-only");
        let day = 24 * 60 * 60;
        let landed = 1_797_249_600; // 14 December 2026, 12:00 UTC
        let mut input = json!({ "state": null, "settings": {}, "feeds": [feed], "now": landed });
        let event = &call(&input).unwrap()["events"][0];
        assert_eq!((&event["kind"], &event["part"]), (&json!("saved"), &json!("Astra")));
        assert_eq!(event["usable_until"], Value::Null);
        assert_eq!(event["listed_until"], landed + 31 * day);

        let until = "Enjoy. Usable until: 2026-12-20T12:00:00Z";
        input["feeds"] = json!([feed.replace("Enjoy.", until)]);
        let event = &call(&input).unwrap()["events"][0];
        assert_eq!(event["usable_until"], landed + 6 * day);
        assert_eq!(event["some_plans"], false);
        assert_eq!(event["listed_until"], landed + 6 * day);
    }

    #[test]
    fn offline_and_nonsense_are_harmless() {
        let offline =
            json!({ "state": "garbage", "settings": {}, "feeds": [null, null], "now": 1 });
        assert_eq!(call(&offline).unwrap()["working"], 0);
        assert!(call(&json!("nonsense")).is_none());
        // SAFETY: null is allowed.
        unsafe {
            assert!(reset_bell_process(std::ptr::null()).is_null());
            reset_bell_free(std::ptr::null_mut());
        }
    }
}
