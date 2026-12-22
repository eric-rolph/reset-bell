# Store submissions

The app is free, without purchases, ads or accounts. Each store reviews it before it goes live.

## Before submitting

**Ask the trackers.** Apple's guideline 5.2.2 lets reviewers ask for proof that a third-party source
permits its use. All five offer public feeds, but only claude-resets.com states a license (CC BY 4.0
for its own catalog). A short written yes from the others removes the likeliest reason for rejection.

> Hello, I made Reset Bell, a free, open-source app that shows a notification when usage limits for
> Claude Code, Codex or Antigravity are reset. It reads your public feed, names your site in every
> item it takes from you, and links to you in its settings and README. It has no ads and no accounts.
> The desktop app asks for the feed every 10 minutes and the phone apps less often, with the user
> agent `reset-bell`. Are you happy for the app to use your feed, also in the app stores? If you
> would prefer something different, such as fewer requests or other wording, I will change it.
> https://github.com/eric-rolph/reset-bell

**Vendor names** appear only where they say which product a reset is about. They are not in the app's
name, icon, subtitle or keywords. Keep it that way.

## Listing

| Field | Text |
| --- | --- |
| Name | Reset Bell |
| Subtitle (Apple, 30 characters) | Know when limits are reset |
| Short description (Google, 80 characters) | Know when AI coding tools reset their usage limits |
| Category | Developer Tools (Google Play: Tools) |
| Price | Free |
| Keywords (Apple) | usage,limit,reset,quota,alert,notification,developer,coding,assistant,menu bar,tracker |
| Pictures | [`packaging/pictures`](pictures), one set per store |
| Privacy policy | https://github.com/eric-rolph/reset-bell/blob/main/PRIVACY.md |
| Support | https://github.com/eric-rolph/reset-bell/issues |

**Description**

> AI coding assistants limit how much you can use them, and now and then the companies behind them
> reset those limits for everyone. Reset Bell tells you when that happens.
>
> It covers Claude Code, Codex and Antigravity. You get one quiet notification per reset, with the
> plans it applies to and, for resets you can save for later, the date to use them by. Click it to
> read the original announcement.
>
> - Choose which products you want to hear about
> - See the history of past resets
> - Silent unless you turn on sound
> - No account, no ads, no tracking
>
> Reset Bell follows five independent trackers and does not know your own usage. It is not affiliated
> with the trackers, or with Anthropic, OpenAI or Google.

On Windows and Mac, replace "See the history of past resets" with "See the latest reset of each
product in the menu". For iPhone, add: "iOS decides when apps may check in the background, so a
notification can arrive hours after a reset. Opening the app checks at once." For Android, add: "Android
decides how often apps may check in the background. If you rarely open the app, a notification can arrive
up to a day after a reset. On Android 12 or later, a setting in the app helps with that."

**Notes for the reviewer**

> No sign-in is needed. The app reads the public RSS and Atom feeds of five independent websites:
> quotareset.dev, antireset.au, allresets.com, si-reset.com and claude-resets.com. It names the source
> of every item and links to the original announcement. New resets are announced a few times a week. To see
> a notification at once, choose "Send a test notification" in the menu (Windows and Mac). On iPhone,
> tap "Turn on notifications"; the Latest and History tabs show live data right away. Start at login
> is off until the user turns it on.

**Privacy answers:** Apple, "Data Not Collected". Microsoft, does not collect personal information.

## Microsoft Store

1. Register as an individual at <https://developer.microsoft.com/microsoft-store/register>. This
   needs a personal Microsoft account, photo ID and a selfie.
2. In Partner Center, create an app and reserve the name "Reset Bell".
3. Copy the three values from Product identity and build the package:
   `packaging\windows-store\build.ps1 -Name ... -Publisher ... -PublisherName ...`
4. Upload `dist\reset-bell-store.msix`. Microsoft signs it.
5. When asked why the app needs `runFullTrust`: "It is a classic Win32 app that shows an icon in the
   system tray, which packaged apps can only do with full trust."

CI runs Microsoft's certification kit on every change, see `store-certification`.
It passes. One optional test, "Blocked executables", lists `ShellExecuteW`, which opens the
announcement in the browser. It concerns Windows in S mode and does not block a submission.

## Apple: Mac and iPhone

1. Join the Apple Developer Program at <https://developer.apple.com/programs/> (paid, yearly).
2. Register the bundle ID `io.github.eric-rolph.reset-bell`. In App Store Connect, create one app with it
   and add both platforms, macOS and iOS. Two apps cannot have the same name.
3. Mac: run `packaging/macos-store.sh` on a Mac and upload the result with Transporter.
4. iPhone: run `ios/build.sh`, open `ios/ResetBell.xcodeproj` in Xcode, choose your team, then
   Product > Archive > Distribute App.
5. Try both through TestFlight before sending them to review.

## Google Play

1. Create a developer account at <https://play.google.com/console/signup> (one-time fee and an ID
   check). A new personal account must first run a closed test in which at least 12 testers take part
   for 14 days in a row.
2. Make an upload key, keep it and its password somewhere safe outside this repository, and build:

   ```sh
   keytool -genkeypair -keystore ~/reset-bell.jks -alias reset-bell -keyalg RSA -keysize 4096 -validity 10000
   android/build-core.sh
   cd android && KEYSTORE=~/reset-bell.jks KEYSTORE_PASSWORD=... gradle bundleRelease
   ```
3. Upload `android/app/build/outputs/bundle/release/app-release.aab`.
4. Data safety: no data collected or shared. Ads: none. Target age: 18 and over.
