package io.github.ericrolph.resetbell

import android.util.AtomicFile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/** Downloads the feeds, keeps the history and passes on what is worth a notification. */
class Checker(
    file: File,
    private val download: suspend (String) -> String? = ::downloadFeed,
    private val patience: Long = 10_000,
    private val notify: (Message) -> Unit,
) {
    data class State(
        val events: List<Event> = emptyList(),
        val lastCheck: Long? = null,
        val working: Int = 0,
        val failed: Boolean = false,
        val settings: Settings = Settings(),
    )

    private val file = AtomicFile(file)
    private val running = Mutex()
    private val downloads = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var core: String? = null
    private var events = JSONArray()
    private val current = MutableStateFlow(load())
    val state: StateFlow<State> = current

    /** For coming back to the app, which also happens after every dialog. */
    suspend fun checkIfDue(now: Long = System.currentTimeMillis()) {
        val state = current.value
        if (state.failed || state.lastCheck == null || now - state.lastCheck !in 0..<60_000) check(now)
    }

    /**
     * Returns the notification it passed on, if any. It finishes even if the screen that started it is gone,
     * for example because the phone was turned. The next screen shows the result.
     */
    suspend fun check(now: Long = System.currentTimeMillis()): Message? = withContext(NonCancellable) {
        if (!running.tryLock()) return@withContext null
        try {
            // One tracker that does not answer must not hold up the others. Its download ends by itself.
            val end = System.nanoTime() / 1_000_000 + patience
            val bodies = Core.feeds.map { downloads.async { download(it) } }.map {
                withTimeoutOrNull((end - System.nanoTime() / 1_000_000).coerceAtLeast(1)) { it.await() }
            }
            val output = withContext(Dispatchers.Default) { Core.check(core, current.value.settings, bodies, now) }
            if (output == null || output.working == 0) {
                current.update { it.copy(failed = true) }
                return@withContext null
            }
            core = output.state
            events = output.events
            current.update {
                it.copy(events = Core.events(events), lastCheck = now, working = output.working, failed = false)
            }
            withContext(Dispatchers.IO) { save() }
            output.message?.let(notify)
            output.message
        } finally {
            running.unlock()
        }
    }

    fun change(settings: Settings) {
        current.update { it.copy(settings = settings) }
        save()
    }

    private fun load(): State {
        // Damaged data only costs the history, which the next check restores.
        return try {
            val json = JSONObject(file.readFully().decodeToString())
            val loaded = json.getJSONArray("events")
            val state = State(
                Core.events(loaded),
                if (json.isNull("last_check")) null else json.getLong("last_check"),
                json.getInt("working"),
                settings = Settings.from(json.getJSONObject("settings")),
            )
            core = if (json.isNull("core")) null else json.getString("core")
            events = loaded
            state
        } catch (_: Exception) {
            State()
        }
    }

    @Synchronized
    private fun save() {
        val state = current.value
        val json = JSONObject()
            .put("core", core ?: JSONObject.NULL)
            .put("events", events)
            .put("last_check", state.lastCheck ?: JSONObject.NULL)
            .put("working", state.working)
            .put("settings", state.settings.toJson())
        try {
            val stream = file.startWrite()
            stream.write(json.toString().encodeToByteArray())
            file.finishWrite(stream)
        } catch (_: IOException) {
            // A full disk must not stop the notifications.
        }
    }
}

/** The same limit as in the core. A broken tracker may send without end. */
private const val MAX_BYTES = 256 * 1024
private const val MAX_MILLISECONDS = 30_000L

private suspend fun downloadFeed(address: String): String? = withContext(Dispatchers.IO) {
    val start = System.nanoTime()
    val connection = URL(address).openConnection() as HttpURLConnection
    try {
        connection.connectTimeout = 8_000
        connection.readTimeout = 8_000
        connection.setRequestProperty("User-Agent", "reset-bell-android/1.0")
        if (connection.responseCode != 200) return@withContext null
        val bytes = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        connection.inputStream.use { input ->
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                bytes.write(buffer, 0, count)
                val milliseconds = (System.nanoTime() - start) / 1_000_000
                if (bytes.size() > MAX_BYTES || milliseconds > MAX_MILLISECONDS) return@withContext null
            }
        }
        bytes.toByteArray().decodeToString()
    } catch (_: Exception) {
        null // Whatever a tracker answers, the others still count.
    } finally {
        connection.disconnect()
    }
}
