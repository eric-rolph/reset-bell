//! The tray (Windows) or menu bar (macOS) app.

use crate::fetch::{self, SourceResult};
use crate::{platform, store, update};
use chrono::{DateTime, Utc};
use reset_bell_core::messages::{self, Toast, day, local_time, problem};
use reset_bell_core::model::{Provider, State};
use std::cell::RefCell;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const CHECK_EVERY: Duration = Duration::from_secs(10 * 60);
const UPDATE_FIRST_DELAY: Duration = Duration::from_secs(2 * 60);
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 3600);
/// Used when no tracker answered, for example right after waking from sleep.
const RETRY_AFTER: Duration = Duration::from_secs(2 * 60);
const RETRIES: u32 = 5;
/// Without this the app would look fine while every tracker had moved or shut down.
const OUTAGE_AFTER: chrono::Duration = chrono::Duration::hours(48);
/// Over an hour of trying. A computer that was off for days is not online the moment it starts.
const OUTAGE_CHECKS: u32 = 12;
/// How soon the menu notices that the user has allowed notifications.
const NOTICE_EVERY: Duration = Duration::from_secs(10);
/// The menu id of an upcoming reset is this and its link.
const UPCOMING_LINK: &str = "upcoming ";
/// The menu id of a saved reset is this and its link.
const SAVED_LINK: &str = "saved ";
const PRIVACY_POLICY: &str = "https://github.com/eric-rolph/reset-bell/blob/main/PRIVACY.md";

/// To the thread that checks the trackers.
enum Request {
    Check,
    /// Read again whether notifications are allowed, and if not, notice when they are.
    Watch,
}

enum Message {
    Menu(String),
    Checked(Vec<SourceResult>),
    /// Whether the system shows no notifications from this app.
    NotificationsOff(bool),
    UpdateAvailable {
        version: String,
        url: String,
    },
    RestartForUpdate,
}

pub fn run(dir: PathBuf, from_notification: bool, updated: bool) -> Result<(), String> {
    update::cleanup_old_binary();
    if let Err(error) = platform::register_app(&dir) {
        eprintln!("notifications may lack the app's name and icon: {error}");
    }
    // Held until the app quits. The system releases it even after a crash.
    let mut held_lock = match if updated { lock_with_retry(&dir)? } else { lock(&dir)? } {
        Some(file) => Some(file),
        None if from_notification => return Ok(()),
        None => {
            let (title, hint) = (
                "Reset Bell is already running",
                "Look for the bell in the system tray or menu bar.",
            );
            if platform::show(problem(title, hint.into())).is_err() {
                platform::alert(&format!("{title}. {hint}"));
            }
            return platform::finish();
        }
    };

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Message>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
        // Otherwise it would come to the front at login, and because macOS puts that off until the first
        // submenu opens, the menu would close by itself then.
        event_loop.set_activate_ignoring_other_apps(false);
    }

    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = proxy.send_event(Message::Menu(event.id.0));
    })));
    let (request, requests) = mpsc::channel();
    let proxy = event_loop.create_proxy();
    std::thread::spawn(move || check_regularly(proxy, requests));

    platform::repair_start_at_login();
    let mut state = store::load(&dir);
    let auto_update_enabled = Arc::new(AtomicBool::new(state.settings.auto_update));
    if !platform::packaged() {
        let proxy = event_loop.create_proxy();
        let enabled = Arc::clone(&auto_update_enabled);
        std::thread::spawn(move || check_updates_regularly(proxy, enabled));
    }
    let mut status = Status { text: "Checking…".into(), notifications_off: false };
    let mut notified_update: Option<String> = None;
    // macOS requires the icon to be created once the event loop is running.
    let mut tray = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _held = &held_lock;
        match event {
            Event::NewEvents(StartCause::Init) => match Tray::new(&state) {
                Ok(new) => {
                    new.refresh(&state, &status);
                    tray = Some(new);
                }
                Err(error) => {
                    eprintln!("cannot create the tray icon: {error}");
                    *control_flow = ControlFlow::ExitWithCode(1);
                }
            },
            Event::UserEvent(Message::Checked(results)) => {
                status.text = record(&mut state, results);
                save(&dir, &state);
                // Windows knows the setting only once the app has sent its first notification.
                let _ = request.send(Request::Watch);
                if let Some(tray) = &tray {
                    tray.refresh(&state, &status);
                }
            }
            Event::UserEvent(Message::NotificationsOff(off)) => {
                status.notifications_off = off;
                if let Some(tray) = &tray {
                    tray.refresh(&state, &status);
                }
            }
            Event::UserEvent(Message::UpdateAvailable { version, url })
                if notified_update.as_deref() != Some(version.as_str()) =>
            {
                notified_update = Some(version.clone());
                notify(
                    Toast {
                        title: format!("Reset Bell {version} is available"),
                        body: "Click to download the latest version.".into(),
                        footer: "Reset Bell".into(),
                        url: Some(url),
                        tag: "app",
                        silent: true,
                    },
                    &state,
                );
            }
            Event::UserEvent(Message::RestartForUpdate) => {
                drop(held_lock.take());
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg(crate::UPDATED).spawn();
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(Message::Menu(id)) => {
                let Some(tray) = &tray else { return };
                match id.as_str() {
                    "quit" => *control_flow = ControlFlow::Exit,
                    "check" => {
                        tray.status.set_text("Checking…");
                        let _ = request.send(Request::Check);
                    }
                    "test" => {
                        status.notifications_off = platform::notifications_off();
                        tray.refresh(&state, &status);
                        // Nothing would appear, so show where to change that.
                        if status.notifications_off {
                            let _ = request.send(Request::Watch);
                            platform::open_notification_settings();
                        } else {
                            notify(messages::sample(), &state);
                        }
                    }
                    "status" => platform::open_notification_settings(),
                    "privacy" => platform::open_url(PRIVACY_POLICY),
                    "login" => {
                        let wanted = tray.login.is_checked();
                        if let Err(error) = platform::set_start_at_login(wanted) {
                            tray.login.set_checked(!wanted);
                            notify(problem("Could not change start at login", error), &state);
                        }
                    }
                    "auto_update" => {
                        if let Some(item) = &tray.auto_update {
                            let wanted = item.is_checked();
                            state.settings.auto_update = wanted;
                            auto_update_enabled.store(wanted, Ordering::Relaxed);
                            save(&dir, &state);
                        }
                    }
                    "sound" => {
                        state.settings.sound = tray.sound.is_checked();
                        save(&dir, &state);
                    }
                    "announced" => {
                        state.settings.announced = tray.announced.is_checked();
                        save(&dir, &state);
                    }
                    "limit_changes" => {
                        state.settings.limit_changes = tray.limit_changes.is_checked();
                        save(&dir, &state);
                    }
                    id => {
                        if let Some(url) =
                            id.strip_prefix(UPCOMING_LINK).or_else(|| id.strip_prefix(SAVED_LINK))
                        {
                            platform::open_url(url);
                        }
                        for (provider, row) in &tray.providers {
                            if row.latest.id().as_ref() == id {
                                if let Some(url) =
                                    state.latest(*provider).and_then(|e| e.url.as_deref())
                                {
                                    platform::open_url(url);
                                }
                            } else if row.enabled.id().as_ref() == id {
                                *state.settings.provider_mut(*provider) = row.enabled.is_checked();
                                save(&dir, &state);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    })
}

/// Returns `None` when another copy of the app holds the lock.
pub fn lock(dir: &Path) -> Result<Option<File>, String> {
    let file = File::create(dir.join("lock")).map_err(|e| e.to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.to_string()),
    }
}

fn lock_with_retry(dir: &Path) -> Result<Option<File>, String> {
    for _ in 0..15 {
        if let Some(file) = lock(dir)? {
            return Ok(Some(file));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(None)
}

fn check_updates_regularly(proxy: EventLoopProxy<Message>, enabled: Arc<AtomicBool>) {
    std::thread::sleep(UPDATE_FIRST_DELAY);
    loop {
        if enabled.load(Ordering::Relaxed) {
            match update::check_and_update() {
                Ok(update::UpdateOutcome::UpToDate) => {}
                Ok(update::UpdateOutcome::UpdatedAndRestarting) => {
                    let _ = proxy.send_event(Message::RestartForUpdate);
                    return;
                }
                Ok(update::UpdateOutcome::Available { version, url }) => {
                    let _ = proxy.send_event(Message::UpdateAvailable { version, url });
                }
                Err(error) => eprintln!("update check failed: {error}"),
            }
        }
        std::thread::sleep(UPDATE_EVERY);
    }
}

fn check_regularly(proxy: EventLoopProxy<Message>, requests: mpsc::Receiver<Request>) {
    let mut failures = 0;
    loop {
        let results = fetch::fetch_all();
        failures = if results.iter().any(|(_, r)| r.is_ok()) { 0 } else { failures + 1 };
        let next = Instant::now() + wait_after(failures);
        if proxy.send_event(Message::Checked(results)).is_err() {
            return;
        }
        loop {
            let off = platform::notifications_off();
            if proxy.send_event(Message::NotificationsOff(off)).is_err() {
                return;
            }
            let left = next.saturating_duration_since(Instant::now());
            match requests.recv_timeout(if off { left.min(NOTICE_EVERY) } else { left }) {
                Err(RecvTimeoutError::Disconnected) => return,
                Ok(Request::Watch) => {}
                Err(RecvTimeoutError::Timeout) if Instant::now() < next => {}
                _ => break,
            }
        }
        // Several clicks on "Check now" need only one check.
        while requests.try_recv().is_ok() {}
    }
}

fn wait_after(failures: u32) -> Duration {
    if (1..=RETRIES).contains(&failures) { RETRY_AFTER } else { CHECK_EVERY }
}

/// Updates the state, shows notifications and returns the status line for the menu.
fn record(state: &mut State, results: Vec<SourceResult>) -> String {
    let now = Utc::now();
    let total = results.len();
    let mut events = Vec::new();
    let mut working = 0;
    for (name, result) in results {
        match result {
            Ok(found) => {
                working += 1;
                events.extend(found);
            }
            Err(error) => eprintln!("{name}: {error}"),
        }
    }
    if working == 0 {
        state.failed_checks = state.failed_checks.saturating_add(1);
        if outage_is_news(state, now) {
            state.outage_reported = true;
            let body = if state.last_success.is_some() {
                "It has had no answer for two days, so it may be missing resets."
            } else {
                "It has had no answer since it started. A firewall or proxy may be in the way."
            };
            notify(problem("Reset Bell cannot reach its trackers", body.into()), state);
        }
        return "Offline or no tracker reachable".into();
    }

    let first_run = !state.initialized;
    state.last_success = Some(now);
    state.outage_reported = false;
    state.failed_checks = 0;
    let news = state.absorb(events, now);
    let toast =
        if first_run { Some(messages::welcome(state, now)) } else { messages::news(&news, now) };
    if let Some(toast) = toast {
        notify(toast, state);
    }
    let checked = now.with_timezone(&chrono::Local).format("%-I:%M %p");
    format!("Checked {checked} ({working} of {total} trackers)")
}

fn outage_is_news(state: &State, now: DateTime<Utc>) -> bool {
    !state.outage_reported
        && state.failed_checks >= OUTAGE_CHECKS
        && state.last_success.is_none_or(|last| now - last > OUTAGE_AFTER)
}

fn notify(mut toast: Toast, state: &State) {
    toast.silent = !state.settings.sound;
    let title = toast.title.clone();
    if let Err(error) = platform::show(toast) {
        eprintln!("cannot show \"{title}\": {error}");
    }
}

fn save(dir: &Path, state: &State) {
    if let Err(error) = store::save(dir, state) {
        eprintln!("cannot save settings: {error}");
    }
}

struct Status {
    text: String,
    notifications_off: bool,
}

struct ProviderRow {
    latest: MenuItem,
    enabled: CheckMenuItem,
}

struct Tray {
    icon: TrayIcon,
    upcoming: Submenu,
    listed_upcoming: RefCell<Vec<(String, Option<String>)>>,
    saved: Submenu,
    /// The text and link of each line in it.
    listed: RefCell<Vec<(String, Option<String>)>>,
    status: MenuItem,
    login: CheckMenuItem,
    auto_update: Option<CheckMenuItem>,
    sound: CheckMenuItem,
    announced: CheckMenuItem,
    limit_changes: CheckMenuItem,
    providers: Vec<(Provider, ProviderRow)>,
}

impl Tray {
    fn new(state: &State) -> Result<Tray, Box<dyn std::error::Error>> {
        let mut settings = state.settings.clone();
        let status = MenuItem::with_id("status", "Checking…", false, None);
        let login = CheckMenuItem::with_id(
            "login",
            "Start at login",
            true,
            platform::starts_at_login(),
            None,
        );
        let auto_update = (!platform::packaged()).then(|| {
            CheckMenuItem::with_id(
                "auto_update",
                "Update automatically",
                true,
                settings.auto_update,
                None,
            )
        });
        let sound = CheckMenuItem::with_id("sound", "Play a sound", true, settings.sound, None);
        let announced = CheckMenuItem::with_id(
            "announced",
            "Resets announced in advance",
            true,
            settings.announced,
            None,
        );
        let limit_changes = CheckMenuItem::with_id(
            "limit_changes",
            "Limit & promo updates",
            true,
            settings.limit_changes,
            None,
        );
        let providers: Vec<(Provider, ProviderRow)> = Provider::ALL
            .into_iter()
            .map(|provider| {
                let name = provider.name();
                let row = ProviderRow {
                    latest: MenuItem::with_id(format!("open {name}"), name, false, None),
                    enabled: CheckMenuItem::with_id(
                        format!("notify {name}"),
                        name,
                        true,
                        *settings.provider_mut(provider),
                        None,
                    ),
                };
                (provider, row)
            })
            .collect();

        let notify_about = Submenu::new("Notify me about", true);
        for (_, row) in &providers {
            notify_about.append(&row.enabled)?;
        }
        notify_about.append_items(&[
            &PredefinedMenuItem::separator(),
            &announced,
            &limit_changes,
        ])?;

        let menu = Menu::new();
        for (_, row) in &providers {
            menu.append(&row.latest)?;
        }
        let upcoming = Submenu::new(upcoming_title(0), false);
        let saved = Submenu::new(saved_title(0), false);
        menu.append(&upcoming)?;
        menu.append(&saved)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&status)?;
        menu.append(&MenuItem::with_id("check", "Check now", true, None))?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&notify_about)?;
        menu.append(&sound)?;
        menu.append(&login)?;
        if let Some(item) = &auto_update {
            menu.append(item)?;
        }
        menu.append(&MenuItem::with_id("test", "Send a test notification", true, None))?;
        menu.append(&MenuItem::with_id("privacy", "Privacy policy", true, None))?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&MenuItem::with_id("quit", "Quit Reset Bell", true, None))?;

        let builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Reset Bell");
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(tray_image()?);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(tray_image()?);
        let icon = builder.build()?;
        Ok(Tray {
            icon,
            upcoming,
            listed_upcoming: RefCell::default(),
            saved,
            listed: RefCell::default(),
            status,
            login,
            auto_update,
            sound,
            announced,
            limit_changes,
            providers,
        })
    }

    /// Lists upcoming scheduled resets that have not landed yet.
    fn list_upcoming(&self, state: &State, now: DateTime<Utc>) {
        let lines: Vec<(String, Option<String>)> = state
            .upcoming(now)
            .into_iter()
            .map(|event| {
                (messages::upcoming_line(event, now).replace('&', "&&"), event.url.clone())
            })
            .collect();
        if *self.listed_upcoming.borrow() == lines {
            return;
        }
        while self.upcoming.remove_at(0).is_some() {}
        for (line, url) in &lines {
            let id = format!("{UPCOMING_LINK}{}", url.as_deref().unwrap_or_default());
            let item = MenuItem::with_id(id, line, url.is_some(), None);
            if let Err(error) = self.upcoming.append(&item) {
                eprintln!("cannot list an upcoming reset: {error}");
            }
        }
        self.upcoming.set_text(upcoming_title(lines.len()));
        self.upcoming.set_enabled(!lines.is_empty());
        self.listed_upcoming.replace(lines);
    }

    /// Lists the saved resets that the user may still have. The app cannot know which ones are used.
    fn list_saved(&self, state: &State) {
        let now = Utc::now();
        let lines: Vec<(String, Option<String>)> = state
            .saved(now)
            .into_iter()
            // An "&" would underline the next letter. Two of them stand for one.
            .map(|event| (messages::saved_line(event, now).replace('&', "&&"), event.url.clone()))
            .collect();
        // The menu may be open, so it is only touched when something is different.
        if *self.listed.borrow() == lines {
            return;
        }
        while self.saved.remove_at(0).is_some() {}
        for (line, url) in &lines {
            let id = format!("{SAVED_LINK}{}", url.as_deref().unwrap_or_default());
            let item = MenuItem::with_id(id, line, url.is_some(), None);
            if let Err(error) = self.saved.append(&item) {
                eprintln!("cannot list a saved reset: {error}");
            }
        }
        self.saved.set_text(saved_title(lines.len()));
        self.saved.set_enabled(!lines.is_empty());
        self.listed.replace(lines);
    }

    fn refresh(&self, state: &State, status: &Status) {
        let now = Utc::now();
        // The usual text would suggest that all is well.
        let off = status.notifications_off;
        self.status.set_text(if off {
            "Notifications are off: open settings"
        } else {
            &status.text
        });
        self.status.set_enabled(off);
        let mut tooltip = String::from("Reset Bell");
        for (provider, row) in &self.providers {
            let Some(event) = state.latest(*provider) else { continue };
            row.latest.set_text(format!("{}   {}", event.headline(), local_time(event.date)));
            row.latest.set_enabled(event.url.is_some());
            tooltip += &format!("\n{}: {}", provider.name(), day(event.date));
        }
        for event in state.upcoming(now) {
            tooltip += &format!("\nUpcoming: {}", messages::upcoming_line(event, now));
        }
        let _ = self.icon.set_tooltip(Some(tooltip));
        self.list_upcoming(state, now);
        self.list_saved(state);
    }
}

fn upcoming_title(count: usize) -> String {
    match count {
        0 => "Upcoming resets: none".into(),
        count => format!("Upcoming resets: {count}"),
    }
}

fn saved_title(count: usize) -> String {
    match count {
        0 => "Saved resets you may still have: none".into(),
        count => format!("Saved resets you may still have: {count}"),
    }
}

fn tray_image() -> Result<Icon, Box<dyn std::error::Error>> {
    // macOS recolors a black silhouette to suit the menu bar.
    let bytes: &[u8] = if cfg!(target_os = "macos") {
        include_bytes!("../assets/menubar.png")
    } else {
        include_bytes!("../assets/tray.png")
    };
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    let mut rgba = vec![0; reader.output_buffer_size().ok_or("the icon is too large")?];
    let info = reader.next_frame(&mut rgba)?;
    rgba.truncate(info.buffer_size());
    Ok(Icon::from_rgba(rgba, info.width, info.height)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_image_loads() {
        tray_image().unwrap();
    }

    #[test]
    fn an_outage_is_reported_once_after_two_days() {
        let now: DateTime<Utc> = "2026-12-20T00:00:00Z".parse().unwrap();
        let mut state = State { failed_checks: OUTAGE_CHECKS, ..Default::default() };
        assert!(outage_is_news(&state, now), "never worked, and the user cannot know that");
        state.failed_checks -= 1;
        assert!(!outage_is_news(&state, now), "give a new installation some time");
        state.failed_checks += 1;
        state.last_success = Some(now - chrono::Duration::hours(47));
        assert!(!outage_is_news(&state, now));
        state.last_success = Some(now - chrono::Duration::hours(49));
        assert!(outage_is_news(&state, now));
        state.outage_reported = true;
        assert!(!outage_is_news(&state, now));
    }

    #[test]
    fn a_computer_back_from_days_off_is_not_an_outage() {
        let mut state = State {
            initialized: true,
            last_success: Some(Utc::now() - chrono::Duration::days(5)),
            ..Default::default()
        };
        let failed = || vec![("tracker", Err("offline".to_string()))];
        for _ in 1..OUTAGE_CHECKS {
            record(&mut state, failed());
            assert!(!state.outage_reported);
        }
        record(&mut state, vec![("tracker", Ok(Vec::new()))]);
        assert_eq!(state.failed_checks, 0);
    }

    #[test]
    fn retries_soon_after_a_failure_but_not_forever() {
        assert_eq!(wait_after(0), CHECK_EVERY);
        assert_eq!(wait_after(1), RETRY_AFTER);
        assert_eq!(wait_after(RETRIES), RETRY_AFTER);
        assert_eq!(wait_after(RETRIES + 1), CHECK_EVERY);
    }
}
