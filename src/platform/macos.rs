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

const AGENT_ID: &str = "io.github.eric-rolph.reset-bell";

type Result<T> = std::result::Result<T, String>;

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

    let answered = RcBlock::new(|granted: Bool, error: *mut NSError| {
        eprintln!("notification permission: granted={}{}", granted.as_bool(), describe(error));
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

pub fn show(toast: &Toast) -> Result<()> {
    let title = toast.title.clone();
    let body = format!("{}\n{}", toast.body, toast.footer);
    if !bundled() {
        return show_with_script(&title, &body);
    }
    let id = toast.url.clone().unwrap_or_else(|| title.clone());
    let with_settings = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the system passes a valid object that outlives the callback.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        eprintln!("notification authorization status: {}", status.0);
        if status == UNAuthorizationStatus::Denied {
            eprintln!("notifications from Reset Bell are turned off in System Settings");
            return;
        }
        deliver(&id, &title, &body);
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .getNotificationSettingsWithCompletionHandler(&with_settings);
    Ok(())
}

fn deliver(id: &str, title: &str, body: &str) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(id),
        &content,
        None,
    );
    let (title, body) = (title.to_owned(), body.to_owned());
    let added = RcBlock::new(move |error: *mut NSError| {
        if error.is_null() {
            eprintln!("notification delivered");
        } else {
            // Permission has not been answered yet, or macOS does not accept this build.
            eprintln!("notification not accepted:{}", describe(error));
            if let Err(error) = show_with_script(&title, &body) {
                eprintln!("fallback failed: {error}");
            }
        }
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

fn agent_plist() -> Result<String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    if exe.contains("/AppTranslocation/") {
        return Err(
            "move Reset Bell to the Applications folder and open it from there first".into()
        );
    }
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{AGENT_ID}</string>
  <key>ProgramArguments</key><array><string>{exe}</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
"#
    ))
}

pub fn starts_at_login() -> bool {
    let current = agent_path().and_then(|path| std::fs::read_to_string(path).ok());
    matches!((current, agent_plist()), (Some(current), Ok(ours)) if current == ours)
}

pub fn set_start_at_login(enabled: bool) -> Result<()> {
    let path = agent_path().ok_or("HOME is not set")?;
    if enabled {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(path, agent_plist()?).map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}
