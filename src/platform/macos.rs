use super::Toast;
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const AGENT_ID: &str = "io.github.eric-rolph.reset-bell";

type Result<T> = std::result::Result<T, String>;

/// Notifications held back while macOS waits for the user's answer to its permission question.
/// Until then it reports the app as denied and would drop them. `None` once it is answered.
static WAITING: Mutex<Option<Vec<Toast>>> = Mutex::new(None);
/// Notifications passed to `show` that macOS has not dealt with yet.
static UNFINISHED: AtomicUsize = AtomicUsize::new(0);

pub fn data_dir() -> Option<PathBuf> {
    home().map(|home| home.join("Library/Application Support/Reset Bell"))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn attach_console() {}

/// macOS only gives notifications to apps that run from an .app bundle.
fn bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class has no Drop impl.
    #[unsafe(super(NSObject))]
    #[name = "ResetBellNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Show banners even while the menu is open.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        /// The announcement's address doubles as the notification's identifier.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let id = response.notification().request().identifier().to_string();
            if id.starts_with("https://") {
                open_url(&id);
            }
            done.call(());
        }
    }
);

/// Sets up click handling and asks for permission. macOS shows its question only once.
pub fn register_app(_data_dir: &Path) -> Result<()> {
    if !bundled() {
        return Ok(());
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    // SAFETY: plain NSObject initializer.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center keeps only a weak reference, and the delegate is needed until the app quits.
    std::mem::forget(delegate);

    *WAITING.lock().unwrap() = Some(Vec::new());
    let answered = RcBlock::new(|granted: Bool, error: *mut NSError| {
        eprintln!("notification permission: granted={}{}", granted.as_bool(), describe(error));
        let held = WAITING.lock().unwrap().take();
        held.into_iter().flatten().for_each(send);
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &answered,
    );
    Ok(())
}

pub fn unregister_app() {}

fn describe(error: *mut NSError) -> String {
    // SAFETY: the system passes null or a valid error that outlives the callback.
    match unsafe { error.as_ref() } {
        Some(error) => format!(" error={}", error.localizedDescription()),
        None => String::new(),
    }
}

pub fn show(toast: Toast) -> Result<()> {
    if !bundled() {
        return show_with_script(&toast.title, &body_of(&toast));
    }
    UNFINISHED.fetch_add(1, Ordering::SeqCst);
    if let Some(waiting) = WAITING.lock().unwrap().as_mut() {
        waiting.push(toast);
        return Ok(());
    }
    send(toast);
    Ok(())
}

/// Notifications are delivered in the background, so a process about to exit must wait for them,
/// and on the first run for the answer to the permission question.
pub fn finish() -> Result<()> {
    let start = Instant::now();
    while UNFINISHED.load(Ordering::SeqCst) > 0 {
        if start.elapsed() > Duration::from_secs(60) {
            return Err("macOS is still waiting for permission to show notifications".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn body_of(toast: &Toast) -> String {
    format!("{}\n{}", toast.body, toast.footer)
}

fn send(toast: Toast) {
    let with_settings = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the system passes a valid object that outlives the callback.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        if status == UNAuthorizationStatus::Denied {
            eprintln!("notifications from Reset Bell are turned off in System Settings");
            UNFINISHED.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        deliver(&toast);
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .getNotificationSettingsWithCompletionHandler(&with_settings);
}

fn deliver(toast: &Toast) {
    let (title, body) = (toast.title.clone(), body_of(toast));
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&title));
    content.setBody(&NSString::from_str(&body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(toast.url.as_ref().unwrap_or(&title)),
        &content,
        None,
    );
    let added = RcBlock::new(move |error: *mut NSError| {
        if error.is_null() {
            eprintln!("notification delivered: {title}");
        } else {
            // macOS refuses apps that were not opened through Finder, the Dock or `open`.
            eprintln!("notification not accepted:{}", describe(error));
            if let Err(error) = show_with_script(&title, &body) {
                eprintln!("fallback failed: {error}");
            }
        }
        UNFINISHED.fetch_sub(1, Ordering::SeqCst);
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&added));
}

/// The text is passed as arguments, never as part of the script.
fn show_with_script(title: &str, body: &str) -> Result<()> {
    let status = Command::new("/usr/bin/osascript")
        .args(["-e", "on run argv"])
        .args(["-e", "display notification (item 2 of argv) with title (item 1 of argv)"])
        .args(["-e", "end run", "--", title, body])
        .stdout(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("osascript: {status}")) }
}

pub fn open_url(url: &str) {
    let _ = Command::new("/usr/bin/open").arg(url).status();
}

fn agent_path() -> Option<PathBuf> {
    home().map(|home| home.join(format!("Library/LaunchAgents/{AGENT_ID}.plist")))
}

/// Goes through `open`, because macOS rejects notifications from a bundle that launchd starts
/// directly.
fn login_command() -> Result<Vec<String>> {
    if !bundled() {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        return Ok(vec![exe.to_string_lossy().into_owned()]);
    }
    let bundle = NSBundle::mainBundle().bundlePath().to_string();
    if bundle.contains("/AppTranslocation/") {
        return Err(
            "move Reset Bell to the Applications folder and open it from there first".into()
        );
    }
    Ok(vec!["/usr/bin/open".into(), bundle])
}

fn agent_plist(command: &[String]) -> String {
    let arguments: String = command
        .iter()
        .map(|part| part.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))
        .map(|part| format!("<string>{part}</string>"))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{AGENT_ID}</string>
  <key>ProgramArguments</key><array>{arguments}</array>
  <key>RunAtLoad</key><true/>
</dict></plist>
"#
    )
}

pub fn starts_at_login() -> bool {
    let current = agent_path().and_then(|path| std::fs::read_to_string(path).ok());
    matches!((current, login_command()), (Some(current), Ok(ours)) if current == agent_plist(&ours))
}

pub fn set_start_at_login(enabled: bool) -> Result<()> {
    let path = agent_path().ok_or("HOME is not set")?;
    if enabled {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(path, agent_plist(&login_command()?)).map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_item_is_a_valid_property_list() {
        let command = ["/usr/bin/open".to_string(), "/Applications/A & <B>.app".to_string()];
        let path = std::env::temp_dir().join(format!("reset-bell-{}.plist", std::process::id()));
        std::fs::write(&path, agent_plist(&command)).unwrap();
        let read = |key: &str| {
            let output = Command::new("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(&path)
                .output()
                .unwrap();
            assert!(output.status.success(), "{key}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        assert_eq!(read("Label"), AGENT_ID);
        assert_eq!(read("ProgramArguments.0"), command[0]);
        assert_eq!(read("ProgramArguments.1"), command[1]);
        std::fs::remove_file(path).unwrap();
    }
}
