use block2::{DynBlock, RcBlock};
use chrono::Utc;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSNumber, NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use reset_bell_core::messages::Toast;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

/// Notifications held back while macOS waits for the user's answer to its permission question.
/// Until then it reports the app as denied and would drop them. `None` once it is answered.
static WAITING: Mutex<Option<Vec<Toast>>> = Mutex::new(None);
/// Notifications passed to `show` that macOS has not dealt with yet.
static UNFINISHED: AtomicUsize = AtomicUsize::new(0);

/// Where a notification keeps the address of its announcement.
const URL_KEY: &str = "url";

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

/// True for Mac App Store builds (which carry an App Store receipt and are updated by the Store).
pub fn packaged() -> bool {
    NSBundle::mainBundle()
        .appStoreReceiptURL()
        .and_then(|url| url.path())
        .is_some_and(|path| Path::new(&path.to_string()).exists())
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

        /// Opens the announcement.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let info = response.notification().request().content().userInfo();
            let url = info.objectForKey(&NSString::from_str(URL_KEY));
            let url =
                url.and_then(|url| url.downcast::<NSString>().ok()).map(|url| url.to_string());
            eprintln!("notification clicked: {url:?}");
            if let Some(url) = url.filter(|url| url.starts_with("https://")) {
                open_url(&url);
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
        send_held();
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &answered,
    );
    Ok(())
}

pub fn unregister_app() {}

fn send_held() {
    let held = WAITING.lock().unwrap().take();
    held.into_iter().flatten().for_each(send);
}

fn describe(error: *mut NSError) -> String {
    // SAFETY: the system passes null or a valid error that outlives the callback.
    match unsafe { error.as_ref() } {
        Some(error) => format!(" error={}", error.localizedDescription()),
        None => String::new(),
    }
}

pub fn show(toast: Toast) -> Result<()> {
    if !bundled() {
        return Err("macOS shows notifications only for the packaged Reset Bell.app".into());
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

/// Whether the user turned them off, or has not yet answered the permission question.
pub fn notifications_off() -> bool {
    if !bundled() {
        return false;
    }
    let (answer, status) = mpsc::channel();
    let with_settings = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the system passes a valid object that outlives the callback.
        let _ = answer.send(unsafe { settings.as_ref() }.authorizationStatus());
    });
    autoreleasepool(|_| {
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&with_settings);
    });
    let status = status.recv_timeout(Duration::from_secs(2));
    if status == Ok(UNAuthorizationStatus::Authorized) {
        // The user may have missed the question and allowed notifications in System Settings.
        send_held();
    }
    matches!(status, Ok(UNAuthorizationStatus::Denied | UNAuthorizationStatus::NotDetermined))
}

pub fn open_notification_settings() {
    open_url("x-apple.systempreferences:com.apple.Notifications-Settings.extension");
}

pub fn alert(_message: &str) {}

#[link(name = "CFNetwork", kind = "framework")]
unsafe extern "C" {
    /// The result belongs to the caller.
    fn CFNetworkCopySystemProxySettings() -> *mut NSDictionary<NSString, AnyObject>;
}

/// The proxy from System Settings > Network.
pub fn proxy() -> Option<String> {
    // SAFETY: a function without arguments. Its dictionary has strings as keys and can be used as an
    // NSDictionary, like every CFDictionary.
    let settings = unsafe { Retained::from_raw(CFNetworkCopySystemProxySettings()) }?;
    let get = |key| settings.objectForKey(&NSString::from_str(key));
    let number = |key| get(key)?.downcast::<NSNumber>().ok().map(|number| number.as_i64());
    if number("HTTPSEnable")? == 0 {
        return None;
    }
    let host = get("HTTPSProxy")?.downcast::<NSString>().ok()?;
    Some(format!("{host}:{}", number("HTTPSPort")?))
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
    if !toast.silent {
        content.setSound(Some(&UNNotificationSound::defaultSound()));
    }
    if let Some(url) = &toast.url {
        let info = NSDictionary::from_slices(
            &[&*NSString::from_str(URL_KEY)],
            &[&*NSString::from_str(url)],
        );
        // SAFETY: the keys and values are strings, which macOS can store.
        unsafe { content.setUserInfo(info.cast_unchecked()) };
    }
    // If this happens to be the active app, macOS replaces a notification that is still in its list
    // without showing the new one. So each one has its own name, and older ones are removed.
    let id = format!("{} {}", toast.tag, Utc::now().timestamp_millis());
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&id),
        &content,
        None,
    );
    let tag = toast.tag;
    let clean = RcBlock::new(move |listed: NonNull<NSArray<UNNotification>>| {
        // SAFETY: the system passes a valid array that outlives the callback.
        let listed = unsafe { listed.as_ref() }.iter().map(|old| old.request().identifier());
        let old: Vec<_> = listed.filter(|old| replaces(tag, &id, &old.to_string())).collect();
        UNUserNotificationCenter::currentNotificationCenter()
            .removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&old));
    });
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.getDeliveredNotificationsWithCompletionHandler(&clean);
    let added = RcBlock::new(move |error: *mut NSError| {
        if error.is_null() {
            eprintln!("notification delivered: {title}");
        } else {
            // macOS refuses apps that were not opened through Finder, the Dock or `open`.
            eprintln!("notification not accepted:{}", describe(error));
        }
        UNFINISHED.fetch_sub(1, Ordering::SeqCst);
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&added));
}

/// Whether the notification `new` takes the place of `old`. Version 1.0.1 used the tag alone as the name.
fn replaces(tag: &str, new: &str, old: &str) -> bool {
    old != new && old.split(' ').next() == Some(tag)
}

pub fn open_url(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Uses the system's own login items, which the user can also see and change in System Settings.
fn login_item() -> Result<Retained<SMAppService>> {
    if !bundled() {
        return Err("only the packaged Reset Bell.app can start at login".into());
    }
    // SAFETY: a plain factory method without preconditions.
    Ok(unsafe { SMAppService::mainAppService() })
}

/// macOS follows the app when it is moved.
pub fn repair_start_at_login() {}

pub fn starts_at_login() -> bool {
    // SAFETY: reads a property.
    login_item().is_ok_and(|item| unsafe { item.status() } == SMAppServiceStatus::Enabled)
}

pub fn set_start_at_login(enabled: bool) -> Result<()> {
    if !enabled && !starts_at_login() {
        return Ok(());
    }
    let item = login_item()?;
    // SAFETY: both only report problems through their error result.
    let result = unsafe {
        if enabled { item.registerAndReturnError() } else { item.unregisterAndReturnError() }
    };
    result.map_err(|e| e.localizedDescription().to_string())?;
    if enabled && !starts_at_login() {
        return Err("Allow Reset Bell in System Settings > General > Login Items.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::replaces;

    #[test]
    fn a_notification_only_replaces_older_ones_of_its_kind() {
        let new = "codex 1797854400000";
        assert!(replaces("codex", new, "codex 1797249600000"));
        assert!(replaces("codex", new, "codex"));
        assert!(!replaces("codex", new, new));
        assert!(!replaces("codex", new, "codex-saved 1797249600000"));
        assert!(!replaces("codex", new, "claude 1797249600000"));
    }
}
