package io.github.ericrolph.resetbell

import android.app.LocaleManager
import android.app.NotificationManager
import android.content.Intent
import android.os.Build
import android.os.LocaleList
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Direction
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import androidx.work.ListenableWorker
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.testing.TestListenableWorkerBuilder
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.FixMethodOrder
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestWatcher
import org.junit.runner.Description
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.regex.Pattern

/** Uses the app like a person would. The first test answers the permission question for the others. */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class JourneyTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val context = instrumentation.targetContext
    private val app = context.applicationContext as ResetBellApp
    private val real = app.checker

    @get:Rule val watcher = object : TestWatcher() {
        override fun failed(e: Throwable, description: Description) = shot("failed-${description.methodName}")

        override fun finished(description: Description) {
            app.checker = real
            device.pressHome()
        }
    }

    private fun text(contains: String): UiObject2 =
        device.wait(Until.findObject(By.textContains(contains)), 60_000)
            ?: throw AssertionError("\"$contains\" is not on the screen")

    private fun tab(name: String) = text(name).also { device.wait(Until.findObjects(By.text(name)), 1000).last().click() }

    private fun shot(name: String) {
        device.waitForIdle()
        device.executeShellCommand("screencap -p /data/local/tmp/$name.png")
    }

    private fun open() {
        context.startActivity(
            context.packageManager.getLaunchIntentForPackage(context.packageName)!!
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
    }

    private fun feed(id: Int, millisecondsAgo: Long): String {
        val format = SimpleDateFormat("EEE, dd MMM yyyy HH:mm:ss 'GMT'", Locale.US)
        format.timeZone = TimeZone.getTimeZone("GMT")
        val date = format.format(Date(System.currentTimeMillis() - millisecondsAgo))
        return "<rss><channel><item><title>Codex Full Reset</title><category>OpenAI Codex</category>" +
            "<link>https://x.com/a/status/$id</link><pubDate>$date</pubDate>" +
            "<description>Example announcement.</description></item></channel></rss>"
    }

    /** Permission, a background check that finds a new reset, and a tap on its notification. */
    @Test fun aNewResetIsNotified() {
        val file = File(context.cacheDir, "journey.json").apply { delete() }
        var body = feed(1, 5 * 86_400_000)
        app.checker = Checker(file, { url -> body.takeIf { url == Core.feeds.first() } }) { Notifier.show(app, it) }
        open()
        text("5 days ago")
        if (Build.VERSION.SDK_INT >= 33) {
            assertFalse(Notifier.enabled(context))
            assertFalse("must not ask before the tap", device.hasObject(By.text("Allow")))
            text("Turn on notifications").click()
            assertTrue("asks", device.wait(Until.hasObject(By.text("Allow")), 20_000))
            for (attempt in 1..10) {
                if (Notifier.enabled(context)) break
                try {
                    device.findObject(By.text("Allow"))?.click()
                } catch (_: StaleObjectException) {
                    // The dialog was moving. It also ignores taps while it slides in.
                }
                Thread.sleep(1500)
            }
            text("5 days ago")
            assertTrue(device.wait(Until.gone(By.text("Turn on notifications")), 5000))
        }
        assertTrue(Notifier.enabled(context))
        device.pressHome()

        body = feed(2, 60_000)
        fun background() = runBlocking { TestListenableWorkerBuilder<CheckWorker>(app).build().doWork() }
        assertEquals(ListenableWorker.Result.success(), background())
        background() // finds nothing new
        val manager = context.getSystemService(NotificationManager::class.java)
        for (i in 1..100) if (manager.activeNotifications.isEmpty()) Thread.sleep(100) // it takes Android a moment
        val shown = manager.activeNotifications
        assertEquals(listOf("Codex limits reset"), shown.map { it.notification.extras.getString("android.title") })
        device.openNotification()
        text("Codex limits reset")
        Thread.sleep(1000) // the shade slides open
        shot("0-notification")
        text("Codex limits reset").click()
        assertTrue("opens the browser", device.wait(Until.hasObject(By.pkg(Pattern.compile(".*(chrome|browser|webview|resolver|android$).*"))), 10_000))
        file.delete()
    }

    /** The button has to lead somewhere even though the permission itself is granted. */
    @Test fun switchedOffInTheSystemSettings() {
        if (Build.VERSION.SDK_INT >= 33) {
            device.executeShellCommand("pm grant ${context.packageName} android.permission.POST_NOTIFICATIONS")
        }
        fun switch(on: Boolean) {
            tab("Settings")
            text("Sound and appearance").click()
            // The first switch on that page is for all notifications. The app's own page has switches too.
            val first = By.pkg("com.android.settings").checkable(true).checked(!on)
            for (attempt in 1..3) {
                try {
                    device.wait(Until.findObject(first), 10_000)?.click()
                } catch (_: StaleObjectException) {
                    // The page was still sliding in.
                }
                for (i in 1..50) if (Notifier.enabled(context) != on) Thread.sleep(100)
                if (Notifier.enabled(context) == on) break
            }
            shot("channel-${if (on) "on" else "off"}")
            assertEquals(on, Notifier.enabled(context))
            open()
        }
        open()
        text("Read the announcement")
        assertTrue(Notifier.enabled(context))
        switch(false)
        text("Allow notifications in Settings").click()
        assertTrue(device.wait(Until.hasObject(By.pkg("com.android.settings")), 10_000))
        shot("allow-in-settings")
        open()
        switch(true)
        text("Read the announcement")
        assertFalse(device.hasObject(By.text("Allow notifications in Settings")))
    }

    @Test fun sentencesStayEnglishOnAGermanPhone() {
        if (Build.VERSION.SDK_INT < 33) return
        val file = File(context.cacheDir, "german.json").apply { delete() }
        val body = feed(1, 5 * 86_400_000) // made before the page, which would otherwise say 4 days
        app.checker = Checker(file, { url -> body.takeIf { url == Core.feeds.first() } }) {}
        val languages = context.getSystemService(LocaleManager::class.java)
        languages.applicationLocales = LocaleList(Locale.GERMAN)
        try {
            open()
            text("5 days ago")
            text("Checked just now with 1 of 5 trackers")
            assertEquals("de", Locale.getDefault().language)
        } finally {
            languages.applicationLocales = LocaleList.getEmptyLocaleList()
            file.delete()
        }
    }

    @Test fun backgroundChecksAreScheduled() {
        val work = WorkManager.getInstance(context).getWorkInfosForUniqueWork(CheckWorker.NAME).get().single()
        assertTrue(work.state == WorkInfo.State.ENQUEUED || work.state == WorkInfo.State.RUNNING)
        assertEquals(15 * 60_000L, work.periodicityInfo!!.repeatIntervalMillis)
    }

    /** The real trackers, for the store pictures. */
    @Test fun liveScreens() {
        open()
        text("Read the announcement")
        shot("1-latest")
        // Below the cards, which can fill more than one screen.
        val checked = By.textContains("of 5 trackers")
        if (!device.hasObject(checked)) {
            device.findObject(By.scrollable(true)).scrollUntil(Direction.DOWN, Until.hasObject(checked))
        }
        text("of 5 trackers")
        shot("latest-end")
        tab("History")
        text("via ")
        shot("2-history")
        text("Antigravity").click()
        assertTrue(device.wait(Until.gone(By.textContains("Codex limits")), 5000))
        tab("Settings")
        text("Notify me about")
        shot("3-settings")
        if (Build.VERSION.SDK_INT >= 31) {
            text("Keep checking").click()
            assertTrue(device.wait(Until.hasObject(By.pkg("com.android.settings")), 10_000))
            shot("app-info")
            open()
            tab("Settings")
        }
        for (wanted in listOf(false, true)) {
            text("Resets announced in advance").click()
            for (i in 1..50) if (app.checker.state.value.settings.announced != wanted) Thread.sleep(100)
            assertEquals(wanted, app.checker.state.value.settings.announced)
            Thread.sleep(500) // a quick second tap would count as a double tap
        }
        tab("Latest")
        device.executeShellCommand("cmd uimode night yes")
        Thread.sleep(2000)
        text("Read the announcement")
        shot("4-dark")
        device.executeShellCommand("cmd uimode night no")
        device.executeShellCommand("settings put system font_scale 2.0")
        Thread.sleep(2000)
        text("Codex")
        shot("5-large-text")
        device.executeShellCommand("settings put system font_scale 1.0")
    }
}
