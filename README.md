<img src="assets/icon-256.png" width="96" alt="">

# Reset Bell

A desktop notification when Anthropic, OpenAI or Google resets usage limits for **Claude Code**,
**Codex** or **Antigravity**. It runs in the Windows 11 system tray or the Mac menu bar.

It covers resets the vendor gives to everyone, not your own 5-hour and weekly windows. It never
asks for an account or reads your usage.

## What you get

- **"Codex limits were reset"** when a reset lands.
- **"Claude Code: saved reset available"** when you get a reset to use whenever you like, with the
  deadline if a tracker lists one.
- **"Codex: a reset is on the way"** when one is promised in advance. You can turn these off.

Click a notification to open the original announcement. The menu shows the latest reset for each
product, lets you mute products, and has **Start at login**, which is off until you turn it on.

<img src="assets/menu-windows.png" width="377" alt="The Reset Bell menu on Windows: the latest reset for each product, Check now, Notify me about, Start at login, Send a test notification and Quit.">

On its first run the app sends one summary of the latest resets, plus any saved reset you can still
use. After that you only hear about new ones.

## Install

You need [Rust](https://rustup.rs) 1.89 or later.

**Windows**

```powershell
cargo install --git https://github.com/eric-rolph/reset-bell
reset-bell
```

**Mac**

```sh
git clone https://github.com/eric-rolph/reset-bell
cd reset-bell
packaging/macos.sh
cp -R "dist/Reset Bell.app" /Applications/
open "/Applications/Reset Bell.app"
```

macOS asks once whether Reset Bell may send notifications. Choose **Allow**. Always start it from
Finder, the Dock or `open`: macOS rejects notifications from an app started directly in a shell.

If you are signed in to GitHub, you can also download a ready-made build from the latest
[CI run](https://github.com/eric-rolph/reset-bell/actions/workflows/ci.yml). These builds are not
signed by a registered developer, so Windows SmartScreen and macOS Gatekeeper warn about them.

## Where the news comes from

Every 10 minutes the app reads the public feeds of five independent trackers:

- [quotareset.dev](https://quotareset.dev)
- [antireset.au](https://antireset.au)
- [allresets.com](https://allresets.com)
- [si-reset.com](https://si-reset.com)
- [claude-resets.com](https://claude-resets.com)

They do most of the work, so please visit them. Each notification names the tracker it came from.

Trackers differ in speed and sometimes miss a reset, so one report is enough to notify you. Reports
with the same link, or within 6 hours of each other for the same product, count as one reset. A
tracker's mistake can therefore reach you as a false alarm. If no tracker answers for two days, the
app tells you.

The app contacts nothing else, and sends no information beyond an ordinary web request.

## Command line

```
reset-bell --check               print the latest resets and the state of each tracker
reset-bell --test-notification   show a sample notification
reset-bell --uninstall           remove settings, start at login and the Windows registration
```

On a Mac, use the menu to send a test notification, and run the other options like this:

```sh
"/Applications/Reset Bell.app/Contents/MacOS/reset-bell" --check
```

If no notification appears, check that Do Not Disturb (Windows) or Focus (Mac) is off and that Reset
Bell is allowed in the system's notification settings.

## Development

`cargo test` runs the tests. [`src/model.rs`](src/model.rs) decides what counts as the same reset
and what is worth a notification, [`src/feeds.rs`](src/feeds.rs) reads the trackers, and
[`src/platform`](src/platform) holds the Windows and Mac code.

Not affiliated with Anthropic, OpenAI, Google or the trackers. [MIT license](LICENSE).
