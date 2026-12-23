<img src="assets/icon-256.png" width="96" alt="">

# Reset Bell

A notification when Anthropic, OpenAI or Google resets usage limits for **Claude Code**,
**Codex** or **Antigravity**. It runs in the Windows 11 system tray, in the Mac menu bar, and on
Android and iPhone.

It covers resets the vendor gives to everyone, not your own 5-hour and weekly windows. It never
asks for an account or reads your usage.

## What you get

- **"Codex limits reset"** when a reset lands.
- **"Claude Code: saved reset available"** when you get a reset to use whenever you like, with the
  deadline if a tracker lists one.
- **"Codex: a reset is on the way"** when one is promised in advance. You can turn these off.

Click a notification to open the original announcement. If a reset is only for some plans, the
notification says so first.

The menu, or the first page on a phone, lists **every saved reset you may still have**: which plans
it is for, if a tracker says so, and when to use it by. If no deadline is known, it stays listed for a
month, because OpenAI's saved resets usually last 30 days. Reset Bell cannot see your account, so check
your usage settings for what you really have.

It is meant to be quiet. Notifications are silent unless you turn on sound, one check never gives
more than one, and a newer one replaces the last one about the same product. Replaying the trackers'
history from September to December 2026 gave 48 notifications in 16 weeks, and never more than 2 in
a day. In the menu you can mute products, see their latest resets, and turn on **Start at login**.

<img src="assets/menu-windows.png" width="377" alt="The Reset Bell menu on Windows: the latest reset for each product, saved resets you may still have, Check now, Notify me about, Start at login, Send a test notification, Privacy policy and Quit.">

On Windows and Mac, the first run sends one notification, about the saved resets you may still have
or the latest resets. After that you only hear about new ones.

## Install

Get the latest version from [Releases](https://github.com/eric-rolph/reset-bell/releases/latest). It
is free.

**Windows 11:** download `reset-bell.exe`, put it where you want to keep it, and open it. Windows
warns about it because it is not signed by a registered developer: choose **More info**, then **Run
anyway**.

**Mac, macOS 13 or later:** download `reset-bell-macos.zip`, open it, and drag Reset Bell to
Applications. Open it once. macOS refuses, because Apple has not checked this app. Then go to
**System Settings > Privacy & Security** and choose **Open Anyway**. When asked whether Reset Bell
may send notifications, choose **Allow**.

**Android 8 or later:** not in Google Play yet. You can build it yourself: run
[`android/build-core.sh`](android/build-core.sh), then open the `android` folder in Android Studio.

**iPhone, iOS 17 or later:** not in the App Store yet. With a Mac and Xcode you can
[build it yourself](ios/build.sh).

To avoid the warnings, build the app yourself with [Rust](https://rustup.rs) 1.89 or later. On
Windows:

```powershell
cargo install --git https://github.com/eric-rolph/reset-bell
reset-bell
```

On a Mac:

```sh
git clone https://github.com/eric-rolph/reset-bell
cd reset-bell
packaging/macos.sh
cp -R "dist/Reset Bell.app" /Applications/
open "/Applications/Reset Bell.app"
```

## Where the news comes from

Every 10 minutes the desktop app reads the public feeds of five independent trackers:

- [quotareset.dev](https://quotareset.dev)
- [antireset.au](https://antireset.au)
- [allresets.com](https://allresets.com)
- [si-reset.com](https://si-reset.com)
- [claude-resets.com](https://claude-resets.com)

Phones decide for themselves when an app may check in the background. iOS allows it a few times a
day. Android allows it about every 15 minutes if you open the app often, but as rarely as once a day
if you have not opened it for a week; on Android 12 or later, a setting in the app helps with that.
Opening the app always checks at once.

The trackers do most of the work, so please visit them. A notification names the tracker it
came from, unless it sums up several resets.

Trackers differ in speed and sometimes miss a reset, so one report is enough to notify you. Reports
with the same link count as one reset. So do reports of the same kind for the same product within 19
hours, because vendors often post again once a reset has reached everyone. A tracker's mistake can
still reach you as a false alarm. If no tracker answers for two days, the Windows and Mac app tells
you. The phone apps say so on their first page.

An announcement opens only if it is a post on X or a page on the vendors' own websites. The app
leaves out links to anywhere else, so that a hacked tracker cannot send you to a fake sign-in page.
Still, anyone can post on X, so be careful if a post asks you to sign in somewhere.

On networks that need a proxy, the desktop app uses the one set in the system's settings. It cannot
use automatic proxy scripts.

The app contacts nothing else, and sends no information beyond an ordinary web request. See the
[privacy policy](PRIVACY.md).

## Command line

```
reset-bell --check               print the latest resets and the state of each tracker
reset-bell --test-notification   show a sample notification
reset-bell --uninstall           remove settings, start at login and the Windows registration
reset-bell --licenses            print the licenses of the software that this app contains
```

On a Mac, use the menu to send a test notification, and run the other options like this:

```sh
"/Applications/Reset Bell.app/Contents/MacOS/reset-bell" --check
```

To remove the app from a Mac, turn off **Start at login**, quit it, and delete it along with
`~/Library/Containers/io.github.eric-rolph.reset-bell`.

If no notification appears, check that Do Not Disturb (Windows) or Focus (Mac) is off. If Reset Bell
is not allowed to notify you, its menu says "Notifications are off" and opens the right settings.

## Development

`cargo test --workspace` runs the tests. [`core`](core/src) reads the feeds, decides what counts as
the same reset and words the notifications, for all versions of the app. [`src`](src) is the Windows
and Mac app. [`ios`](ios) and [`android`](android) are the phone apps, which reach the core through
[`bridge`](bridge/src). CI also runs the finished apps on Windows, on a Mac, in the iPhone simulator
and on two versions of Android, and Microsoft's store certification.

[`packaging/STORES.md`](packaging/STORES.md) describes the store submissions.

Not affiliated with Anthropic, OpenAI, Google or the trackers. [MIT license](LICENSE), and the
[licenses of the software it contains](THIRD-PARTY-LICENSES.txt).
