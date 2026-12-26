use reset_bell_core::messages::Toast;
use std::path::{Path, PathBuf};
use windows::{
    ApplicationModel::{Package, StartupTask, StartupTaskState},
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
    },
    Win32::{
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{MB_ICONINFORMATION, MessageBoxW, SW_SHOWNORMAL},
        },
    },
    core::{HSTRING, w},
};
use windows_registry::CURRENT_USER;

/// Identifies the app to Windows, which shows its name and icon above every notification.
const APP_ID: &str = "ResetBell.App";
const APP_KEY: &str = r"Software\Classes\AppUserModelId\ResetBell.App";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Reset Bell";
/// Where Windows notes which startup apps the user has turned off. Windows owns it, so it is only read.
const STARTUP_SWITCHES: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const PROXY_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
/// Named in the Store package's manifest.
const STARTUP_TASK: &str = "ResetBell";
const STARTUP_HINT: &str = "Turn on Reset Bell in Settings > Apps > Startup.";

type Result<T> = std::result::Result<T, String>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Whether this copy came from the Microsoft Store. Its package then provides the name, the icon and
/// start at login, and Windows removes all of its data with it.
pub fn packaged() -> bool {
    Package::Current().is_ok()
}

pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Reset Bell"))
}

/// The app has no console of its own, so command line output goes to the one it was started from.
pub fn attach_console() {
    // SAFETY: takes no pointers. It fails harmlessly when there is no parent console.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

pub fn register_app(data_dir: &Path) -> Result<()> {
    if packaged() {
        return Ok(());
    }
    let icon = write_icon(data_dir);
    let key = CURRENT_USER.create(APP_KEY).map_err(text)?;
    key.set_string("DisplayName", "Reset Bell").map_err(text)?;
    key.set_string("IconUri", icon.to_string_lossy().as_ref()).map_err(text)
}

fn write_icon(data_dir: &Path) -> PathBuf {
    let icon = data_dir.join("icon.png");
    let image = include_bytes!("../../assets/icon-256.png");
    if std::fs::read(&icon).ok().as_deref() != Some(image)
        && let Err(error) = std::fs::write(&icon, image)
    {
        eprintln!("cannot write {}: {error}", icon.display());
    }
    icon
}

pub fn unregister_app() {
    let _ = CURRENT_USER.remove_tree(APP_KEY);
}

pub fn show(toast: Toast) -> Result<()> {
    let document = XmlDocument::new().map_err(text)?;
    document.LoadXml(&HSTRING::from(toast_xml(&toast))).map_err(text)?;
    let notification = ToastNotification::CreateToastNotification(&document).map_err(text)?;
    notification.SetTag(&HSTRING::from(toast.tag)).map_err(text)?;
    notifier()?.Show(&notification).map_err(text)?;
    // Asked only afterwards: Windows may not know the setting until it gets a notification.
    if notifications_off() {
        return Err("notifications are turned off in Windows Settings".into());
    }
    Ok(())
}

fn notifier() -> Result<ToastNotifier> {
    if packaged() {
        ToastNotificationManager::CreateToastNotifier()
    } else {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
    }
    .map_err(text)
}

/// Whether they are turned off for this app or for all, by the user or an administrator. Windows does
/// not know the setting before an app's first notification.
pub fn notifications_off() -> bool {
    matches!(
        notifier().map(|notifier| notifier.Setting()),
        Ok(Ok(NotificationSetting::DisabledForApplication
            | NotificationSetting::DisabledForUser
            | NotificationSetting::DisabledByGroupPolicy))
    )
}

pub fn open_notification_settings() {
    open_url("ms-settings:notifications");
}

/// For what must be said when no notification can be shown.
pub fn alert(message: &str) {
    let message = HSTRING::from(message);
    // SAFETY: both strings are null terminated and outlive the call.
    unsafe { MessageBoxW(None, &message, w!("Reset Bell"), MB_ICONINFORMATION) };
}

/// The proxy from Windows Settings.
pub fn proxy() -> Option<String> {
    let settings = CURRENT_USER.open(PROXY_KEY).ok()?;
    if settings.get_u32("ProxyEnable").ok()? == 0 {
        return None;
    }
    https_proxy(&settings.get_string("ProxyServer").ok()?)
}

/// Windows has either one address for everything or a list like `http=a:80;https=b:80`.
fn https_proxy(setting: &str) -> Option<String> {
    let address = if setting.contains('=') {
        setting.split(';').find_map(|part| part.trim().strip_prefix("https="))?
    } else {
        setting.trim()
    };
    (!address.is_empty()).then(|| address.to_owned())
}

/// Gives Windows a moment to take over the notification before the process exits.
pub fn finish() -> Result<()> {
    std::thread::sleep(std::time::Duration::from_secs(1));
    Ok(())
}

/// Protocol activation lets Windows open the link itself, so clicks still work from the
/// notification center after the app has quit.
fn toast_xml(toast: &Toast) -> String {
    let (launch, action) = match &toast.url {
        Some(url) => {
            let url = escape(url);
            (
                format!(r#" activationType="protocol" launch="{url}""#),
                format!(
                    r#"<actions><action content="View announcement" activationType="protocol" arguments="{url}"/></actions>"#
                ),
            )
        }
        // The Store version is started again by a click. This argument tells it why.
        None => (format!(r#" launch="{}""#, crate::FROM_NOTIFICATION), String::new()),
    };
    let audio = if toast.silent { r#"<audio silent="true"/>"# } else { "" };
    format!(
        r#"<toast{launch}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text><text placement="attribution">{}</text></binding></visual>{action}{audio}</toast>"#,
        escape(&toast.title),
        escape(&toast.body),
        escape(&toast.footer),
    )
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push('\n'),
            // Other control characters are not allowed in XML, even escaped.
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn open_url(url: &str) {
    // SAFETY: both strings are null terminated and outlive the call.
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
}

fn run_command() -> Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe().map_err(text)?.display()))
}

/// Runs on its own thread, because waiting for Windows would block the app's window thread.
fn startup_task(change: Option<bool>) -> Result<StartupTaskState> {
    std::thread::spawn(move || {
        let task = StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK))?.join()?;
        match change {
            Some(true) => task.RequestEnableAsync()?.join(),
            Some(false) => task.Disable().and_then(|()| task.State()),
            None => task.State(),
        }
    })
    .join()
    .map_err(|_| "the startup task could not be read".to_owned())?
    .map_err(|e: windows::core::Error| e.to_string())
}

pub fn starts_at_login() -> bool {
    if packaged() {
        let state = startup_task(None);
        return matches!(state, Ok(StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy));
    }
    matches!((startup_entry(), run_command()), (Some(entry), Ok(ours)) if entry == ours)
        && !turned_off_in_windows()
}

fn startup_entry() -> Option<String> {
    CURRENT_USER.open(RUN_KEY).and_then(|key| key.get_string(RUN_VALUE)).ok()
}

/// In Task Manager or in Settings > Apps > Startup. An odd first byte means off.
fn turned_off_in_windows() -> bool {
    CURRENT_USER
        .open(STARTUP_SWITCHES)
        .and_then(|key| key.get_value(RUN_VALUE))
        .is_ok_and(|value| value.first().is_some_and(|first| first % 2 == 1))
}

/// Keeps "Start at login" working when the program was moved, or replaced by a newer one elsewhere.
/// As long as the old file exists, it may be the one that the user wants to start.
pub fn repair_start_at_login() {
    let gone = |entry: String| !Path::new(entry.trim_matches('"')).exists();
    if !packaged()
        && startup_entry().is_some_and(gone)
        && let Err(error) = write_startup_entry()
    {
        eprintln!("cannot repair start at login: {error}");
    }
}

fn write_startup_entry() -> Result<()> {
    let key = CURRENT_USER.create(RUN_KEY).map_err(text)?;
    key.set_string(RUN_VALUE, run_command()?).map_err(text)
}

pub fn set_start_at_login(enabled: bool) -> Result<()> {
    if packaged() {
        return match (enabled, startup_task(Some(enabled))?) {
            (true, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy) => Ok(()),
            (true, _) => Err(STARTUP_HINT.into()),
            (false, _) => Ok(()),
        };
    }
    if enabled {
        write_startup_entry()?;
        return if turned_off_in_windows() { Err(STARTUP_HINT.into()) } else { Ok(()) };
    }
    let key = CURRENT_USER.create(RUN_KEY).map_err(text)?;
    if key.get_string(RUN_VALUE).is_ok() {
        key.remove_value(RUN_VALUE).map_err(text)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_text_cannot_break_out_of_the_xml() {
        let toast = Toast {
            title: "a <b> & \"c\"".into(),
            body: "</text><action/>\u{0}\u{b}\nnext line".into(),
            footer: "🚀".into(),
            url: Some("https://example.com/?a=1&b=2".into()),
            tag: "t",
            silent: true,
        };
        let xml = toast_xml(&toast);
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let texts: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .map(|n| n.text().unwrap())
            .collect();
        assert_eq!(texts, ["a <b> & \"c\"", "</text><action/>  \nnext line", "🚀"]);
        assert_eq!(doc.root_element().attribute("launch"), Some("https://example.com/?a=1&b=2"));
        assert_eq!(doc.descendants().filter(|n| n.has_tag_name("action")).count(), 1);
        XmlDocument::new().unwrap().LoadXml(&HSTRING::from(xml)).unwrap();
    }

    #[test]
    fn toast_without_a_link_has_no_button() {
        let toast = Toast {
            url: None,
            title: "t".into(),
            body: "b".into(),
            footer: "f".into(),
            tag: "t",
            silent: false,
        };
        let xml = toast_xml(&toast);
        assert!(!xml.contains("action") && !xml.contains("silent"));
        assert!(xml.starts_with(r#"<toast launch="--from-notification">"#), "{xml}");
    }

    #[test]
    fn reads_both_forms_of_the_proxy_setting() {
        assert_eq!(https_proxy("10.0.0.1:8080").as_deref(), Some("10.0.0.1:8080"));
        assert_eq!(https_proxy("http=a:80; https=b:81;ftp=c:82").as_deref(), Some("b:81"));
        assert_eq!(https_proxy("socks=a:1080"), None);
        assert_eq!(https_proxy(""), None);
    }

    /// Changes nothing in the registry, only in a folder of its own.
    #[test]
    fn an_icon_in_use_is_no_reason_to_stop() {
        let dir = std::env::temp_dir().join(format!("reset-bell-icon-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("icon.png")).unwrap(); // cannot be written as a file
        assert!(write_icon(&dir).ends_with("icon.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
