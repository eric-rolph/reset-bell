package io.github.ericrolph.resetbell

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger

@RunWith(AndroidJUnit4::class)
class CheckerTest {
    private val file = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "test.json")
    private val now = 1_797_854_400_000 // 21 December 2026, 12:00 UTC
    private val old = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
    private val new = feed(2, "Mon, 21 Dec 2026 11:00:00 GMT")
    private val sent = mutableListOf<Message>()

    @After fun cleanUp() {
        file.delete()
    }

    private fun feed(id: Int, date: String) =
        "<rss><channel><item><title>Claude Banked Reset</title><category>Claude Code</category>" +
            "<link>https://x.com/a/status/$id</link><pubDate>$date</pubDate>" +
            "<description>Enjoy 🚀 “it”.\n\nScope: Claude Max plans · Usable until: 2026-12-25T07:59:00.000Z</description>" +
            "</item></channel></rss>"

    private fun checker(body: () -> String?) = Checker(file, { body() }) { sent += it }

    @Test fun sources() {
        assertEquals(5, Core.feeds.size)
        assertTrue(Core.feeds.all { it.startsWith("https://") })
    }

    @Test fun aNewResetIsNotifiedOnceAndSurvivesARestart() = runBlocking {
        assertNull("the first check only records", checker { old }.check(now))
        val second = checker { new }
        assertEquals("loaded from disk", 1, second.state.value.events.size)
        val message = second.check(now)!!
        assertEquals("Claude Code: saved reset available", message.title)
        val until = SimpleDateFormat("MMM d, h:mm a", Locale.US).format(Date(1_798_185_540_000))
        assertEquals("For Claude Max plans. Use it by $until. Enjoy 🚀 “it”.", message.body)
        assertEquals(1_798_185_540_000, second.state.value.events[0].usableUntil)
        assertEquals(1_798_185_540_000, second.state.value.events[0].listedUntil)
        assertNull(checker { new }.check(now))
        assertEquals(listOf(message), sent)
    }

    @Test fun aSavedResetWithoutADeadlineIsListedForAMonth() = runBlocking {
        val body = old.replace(" · Usable until: 2026-12-25T07:59:00.000Z", "").replace("Banked", "Banked Fable-only")
        checker { body }.check(now)
        val event = checker { null }.state.value.events[0]
        assertEquals("Fable", event.part)
        assertEquals("Claude Max plans", event.scope)
        assertNull(event.usableUntil)
        assertEquals(now + 24 * 86_400_000L, event.listedUntil) // it is a week old
    }

    /** Version 1.0.1 did not know these two fields yet. */
    @Test fun historyFromAnOlderVersionIsKept() = runBlocking {
        checker { old }.check(now)
        val json = JSONObject(file.readText())
        json.getJSONArray("events").getJSONObject(0).apply { remove("part"); remove("listed_until") }
        file.writeText(json.toString())
        val updated = checker { old }
        assertNull(updated.state.value.events.single().listedUntil)
        assertNull(updated.check(now))
        assertEquals(1_798_185_540_000, updated.state.value.events.single().listedUntil)
    }

    @Test fun offlineKeepsWhatIsKnown() = runBlocking {
        var body: String? = old
        val checker = checker { body }
        checker.check(now)
        body = null
        checker.check(now)
        assertTrue(checker.state.value.failed)
        assertEquals(1, checker.state.value.events.size)
        body = "<html>Sign in to this Wi-Fi</html>"
        checker.check(now)
        assertTrue(checker.state.value.failed)
    }

    @Test fun aMutedProductStaysSilent() = runBlocking {
        checker { old }.apply { check(now) }.change(Settings(claude = false))
        val checker = checker { new }
        assertFalse("saved at once", checker.state.value.settings.claude)
        assertNull(checker.check(now))
        assertEquals(2, checker.state.value.events.size)
    }

    @Test fun twoChecksAtOnceAreOne() = runBlocking {
        val downloads = AtomicInteger()
        val checker = Checker(file, { downloads.incrementAndGet(); delay(200); old }) { sent += it }
        listOf(async { checker.check(now) }, async { checker.check(now) }).forEach { it.await() }
        assertEquals(5, downloads.get())
    }

    @Test fun comingBackSoonDoesNotCheckAgain() = runBlocking {
        val downloads = AtomicInteger()
        val checker = Checker(file, { downloads.incrementAndGet(); old }) { sent += it }
        checker.checkIfDue(now)
        checker.checkIfDue(now + 59_000)
        assertEquals("one check", 5, downloads.get())
        checker.checkIfDue(now + 61_000)
        assertEquals(10, downloads.get())
    }

    @Test fun aSilentTrackerDoesNotHoldUpTheOthers() = runBlocking {
        val checker = Checker(file, { if (it == Core.feeds.first()) delay(20_000); old }, patience = 500) { sent += it }
        val start = System.nanoTime()
        checker.check(now)
        assertEquals(4, checker.state.value.working)
        assertTrue((System.nanoTime() - start) / 1_000_000 < 3000)
    }

    @Test fun turningThePhoneDoesNotLoseACheck() = runBlocking {
        val checker = Checker(file, { delay(500); old }) { sent += it }
        val screen = launch { checker.checkIfDue(now) }
        delay(100)
        screen.cancel()
        checker.checkIfDue(now) // the new screen, while the first check still runs
        screen.join()
        assertEquals(now, checker.state.value.lastCheck)
        assertEquals(5, checker.state.value.working)
    }

    @Test fun aDamagedFileStartsOver() {
        file.writeText("{ half")
        assertTrue(checker { null }.state.value.events.isEmpty())
    }
}
