package io.github.ericrolph.resetbell

import org.json.JSONArray
import org.json.JSONObject

data class Settings(
    val claude: Boolean = true,
    val codex: Boolean = true,
    val antigravity: Boolean = true,
    val announced: Boolean = true,
    val limitChanges: Boolean = true,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("claude", claude).put("codex", codex)
        .put("antigravity", antigravity).put("announced", announced)
        .put("limit_changes", limitChanges)

    companion object {
        fun from(json: JSONObject) = Settings(
            json.optBoolean("claude", true), json.optBoolean("codex", true),
            json.optBoolean("antigravity", true), json.optBoolean("announced", true),
            json.optBoolean("limit_changes", true),
        )
    }
}

/** Times are in milliseconds since 1970. */
data class Event(
    val provider: String,
    val kind: String,
    val headline: String,
    val text: String,
    val scope: String?,
    val part: String?,
    val source: String,
    val url: String?,
    val date: Long,
    val usableUntil: Long?,
    val somePlans: Boolean,
    /** Only for a saved reset: until when to show it as one that the user may still have. */
    val listedUntil: Long?,
) {
    val id get() = "$provider $kind $date"
}

data class Message(val title: String, val body: String, val footer: String, val url: String?, val tag: String)

/** The shared Rust core in `bridge`. It decides what is a new reset and what to say about it. */
object Core {
    class Output(val state: String, val working: Int, val message: Message?, val events: JSONArray)

    init {
        System.loadLibrary("reset_bell_bridge")
    }

    val feeds: List<String> = JSONArray(sources().decodeToString()).let { list ->
        List(list.length()) { list.getString(it) }
    }

    /** `bodies` are in the order of [feeds], with null for those that failed. */
    fun check(state: String?, settings: Settings, bodies: List<String?>, now: Long): Output? {
        val input = JSONObject()
            .put("state", state ?: JSONObject.NULL)
            .put("settings", settings.toJson())
            .put("feeds", JSONArray(bodies.map { it ?: JSONObject.NULL }))
            .put("now", now / 1000)
        val output = process(input.toString().encodeToByteArray()) ?: return null
        val json = JSONObject(output.decodeToString())
        return Output(
            json.getString("state"),
            json.getInt("working"),
            json.optJSONObject("notification")?.let {
                Message(it.getString("title"), it.getString("body"), it.getString("footer"), it.text("url"), it.getString("tag"))
            },
            json.getJSONArray("events"),
        )
    }

    fun events(json: JSONArray): List<Event> = List(json.length()) { json.getJSONObject(it) }.map {
        Event(
            it.getString("provider"), it.getString("kind"), it.getString("headline"), it.getString("text"),
            it.text("scope"), it.text("part"), it.getString("source"), it.text("url"),
            it.getLong("date") * 1000, it.time("usable_until"), it.optBoolean("some_plans"), it.time("listed_until"),
        )
    }

    private fun JSONObject.time(key: String) = if (isNull(key)) null else getLong(key) * 1000

    private fun JSONObject.text(key: String) = if (isNull(key)) null else getString(key)

    @JvmStatic private external fun sources(): ByteArray

    @JvmStatic private external fun process(input: ByteArray): ByteArray?
}
