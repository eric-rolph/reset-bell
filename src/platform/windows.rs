use reset_bell_core::messages::Toast;
use std::path::{Path, PathBuf};
use windows::{
    ApplicationModel::{Package, StartupTask, StartupTaskState},
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
    Win32::{
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, w},
};
use windows_registry::CURRENT_USER;

/// Identifies the app to Windows, which shows its name and icon above every notification.
const APP_ID: &str = "ResetBell.App";
const APP_KEY: &str = r"Software\Classes\AppUserModelId\ResetBell.App";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Reset Bell";
/// Named in the Store package's manifest.
const STARTUP_TASK: &str = "ResetBell";

type Result<T> = std::result::Result<T, String>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Whether this copy came from the Microsoft Store. Its package then provides the name, the icon and
/// start at login, and Windows removes all of its data with it.
fn packaged() -> bool {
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
    let icon = data_dir.join("icon.png");
    std::fs::write(&icon, include_bytes!("../../assets/icon-256.png")).map_err(text)?;
    let key = CURRENT_USER.create(APP_KEY).map_err(text)?;
    key.set_string("DisplayName", "Reset Bell").map_err(text)?;
    key.set_string("IconUri", icon.to_string_lossy().as_ref()).map_err(text)
}

pub fn unregister_app() {
    let _ = CURRENT_USER.remove_tree(APP_KEY);
}

pub fn show(toast: Toast) -> Result<()> {
    let document = XmlDocument::new().map_err(text)?;
    document.LoadXml(&HSTRING::from(toast_xml(&toast))).map_err(text)?;
    let notification = ToastNotification::CreateToastNotification(&document).map_err(text)?;
    notification.SetTag(&HSTRING::from(toast.tag)).map_err(text)?;
    let notifier = if packaged() {
        ToastNotificationManager::CreateToastNotifier()
    } else {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
    }
    .map_err(text)?;
    match notifier.Setting() {
        Ok(NotificationSetting::DisabledForApplication) => {
            return Err("notifications from Reset Bell are turned off in Windows Settings".into());
        }
        Ok(NotificationSetting::DisabledForUser) => {
            return Err("notifications are turned off in Windows Settings".into());
        }
        // Windows does not know the setting before an app's first notification.
        _ => {}
    }
    notifier.Show(&notification).map_err(text)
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
        None => Default::default(),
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
            // Control characters are not allowed in XML, even escaped.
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
    let current = CURRENT_USER.open(RUN_KEY).and_then(|key| key.get_string(RUN_VALUE));
    matches!((current, run_command()), (Ok(current), Ok(ours)) if current == ours)
}

pub fn set_start_at_login(enabled: bool) -> Result<()> {
    if packaged() {
        return match (enabled, startup_task(Some(enabled))?) {
            (true, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy) => Ok(()),
            (true, _) => Err("Turn on Reset Bell in Settings > Apps > Startup.".into()),
            (false, _) => Ok(()),
        };
    }
    let key = CURRENT_USER.create(RUN_KEY).map_err(text)?;
    if enabled {
        key.set_string(RUN_VALUE, run_command()?).map_err(text)
    } else if key.get_string(RUN_VALUE).is_ok() {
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
            body: "</text><action/>\u{0}\u{b}".into(),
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
        assert_eq!(texts, ["a <b> & \"c\"", "</text><action/>  ", "🚀"]);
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
        assert!(!xml.contains("action") && !xml.contains("launch") && !xml.contains("silent"));
    }
}
