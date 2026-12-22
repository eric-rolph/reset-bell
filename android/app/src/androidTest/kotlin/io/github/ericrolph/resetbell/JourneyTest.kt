package io.github.ericrolph.resetbell

import android.app.NotificationManager
import android.content.Intent
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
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
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestWatcher
import org.junit.runner.Description
import org.junit.runner.RunWith
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.regex.Pattern

/** Uses the app like a person would. */
@RunWith(AndroidJUnit4::class)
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
        device.wait(Until.findObject(By.textContains(contains)), 20_000)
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
            device.wait(Until.findObject(By.text("Allow")), 10_000).click()
            assertTrue(device.wait(Until.gone(By.text("Turn on notifications")), 5000))
        }
        assertTrue(Notifier.enabled(context))
        device.pressHome()

        body = feed(2, 60_000)
        fun background() = runBlocking { TestListenableWorkerBuilder<CheckWorker>(app).build().doWork() }
        assertEquals(ListenableWorker.Result.success(), background())
        background() // finds nothing new
        val shown = context.getSystemService(NotificationManager::class.java).activeNotifications
        assertEquals(listOf("Codex limits reset"), shown.map { it.notification.extras.getString("android.title") })
        device.openNotification()
        text("Codex limits reset")
        Thread.sleep(1000) // the shade slides open
        shot("0-notification")
        text("Codex limits reset").click()
        assertTrue("opens the browser", device.wait(Until.hasObject(By.pkg(Pattern.compile(".*(chrome|browser|webview|resolver|android$).*"))), 10_000))
        file.delete()
    }

    @Test fun backgroundChecksAreScheduled() {
        val work = WorkManager.getInstance(context).getWorkInfosForUniqueWork(CheckWorker.NAME).get().single()
        assertTrue(work.state == WorkInfo.State.ENQUEUED || work.state == WorkInfo.State.RUNNING)
        assertEquals(15 * 60_000L, work.periodicityInfo!!.repeatIntervalMillis)
    }

    /** The real trackers, for the store pictures. */
    @Test fun liveScreens() {
        open()
        text("of 5 trackers")
        shot("1-latest")
        tab("History")
        text("via ")
        shot("2-history")
        text("Antigravity").click()
        assertTrue(device.wait(Until.gone(By.textContains("Codex limits")), 5000))
        tab("Settings")
        text("Notify me about")
        shot("3-settings")
        for (wanted in listOf(false, true)) {
            text("Resets announced in advance").click()
            for (i in 1..50) if (app.checker.state.value.settings.announced != wanted) Thread.sleep(100)
            assertEquals(wanted, app.checker.state.value.settings.announced)
            Thread.sleep(500) // a quick second tap would count as a double tap
        }
        tab("Latest")
        device.executeShellCommand("cmd uimode night yes")
        Thread.sleep(2000)
        text("of 5 trackers")
        shot("4-dark")
        device.executeShellCommand("cmd uimode night no")
        device.executeShellCommand("settings put system font_scale 2.0")
        Thread.sleep(2000)
        text("Codex")
        shot("5-large-text")
        device.executeShellCommand("settings put system font_scale 1.0")
    }
}
