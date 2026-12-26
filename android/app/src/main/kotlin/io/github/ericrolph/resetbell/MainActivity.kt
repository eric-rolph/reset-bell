package io.github.ericrolph.resetbell

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.format.DateFormat
import android.text.format.DateUtils
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import android.provider.Settings as AndroidSettings

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val checker = (application as ResetBellApp).checker
        setContent {
            MaterialTheme(if (isSystemInDarkTheme()) darkColors else lightColors) { ResetBell(checker) }
        }
    }
}

private val lightColors = lightColorScheme(
    primary = Color(0xFFA84B00), onPrimary = Color.White,
    secondaryContainer = Color(0xFFFFDDB0), onSecondaryContainer = Color(0xFF2B1700),
    background = Color(0xFFF6F7FA), onBackground = Color(0xFF1A1C22),
    surface = Color(0xFFF6F7FA), onSurface = Color(0xFF1A1C22), onSurfaceVariant = Color(0xFF555B69),
    surfaceContainer = Color(0xFFECEEF3), outline = Color(0xFF747A88), outlineVariant = Color(0xFFD9DCE4),
)
private val darkColors = darkColorScheme(
    primary = Color(0xFFFFB224), onPrimary = Color(0xFF2B1700),
    secondaryContainer = Color(0xFF5A3A00), onSecondaryContainer = Color(0xFFFFDDB0),
    background = Color(0xFF12151C), onBackground = Color(0xFFE6E8EE),
    surface = Color(0xFF12151C), onSurface = Color(0xFFE6E8EE), onSurfaceVariant = Color(0xFFB0B6C4),
    surfaceContainer = Color(0xFF1D2433), outline = Color(0xFF8A90A0), outlineVariant = Color(0xFF343B4B),
)

private val products = listOf("Claude Code", "Codex", "Antigravity")
private val tabs = listOf("Latest" to R.drawable.ic_bell, "History" to R.drawable.ic_history, "Settings" to R.drawable.ic_settings)
private val page = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ResetBell(checker: Checker) {
    val state by checker.state.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var tab by rememberSaveable { mutableIntStateOf(0) }
    LifecycleResumeEffect(checker) {
        scope.launch { checker.checkIfDue() }
        onPauseOrDispose {}
    }
    Scaffold(
        topBar = {
            TopAppBar(title = {
                Text(if (tab == 0) "Reset Bell" else tabs[tab].first, Modifier.semantics { heading() })
            })
        },
        bottomBar = {
            NavigationBar {
                tabs.forEachIndexed { index, (name, icon) ->
                    NavigationBarItem(
                        selected = tab == index,
                        onClick = { tab = index },
                        icon = { Icon(painterResource(icon), null) },
                        label = { Text(name) },
                    )
                }
            }
        },
    ) { padding ->
        val modifier = Modifier.fillMaxSize().padding(padding)
        when (tab) {
            0 -> Latest(state, modifier) { checker.check() }
            1 -> History(state.events, modifier)
            else -> SettingsPage(state.settings, checker::change, modifier)
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Latest(state: Checker.State, modifier: Modifier, check: suspend () -> Unit) {
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    // Keeps "3 hours ago" and expired saved resets current while the app stays open.
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(30_000)
            value = System.currentTimeMillis()
        }
    }
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            scope.launch {
                refreshing = true
                try {
                    check()
                } finally {
                    refreshing = false
                }
            }
        },
        modifier = modifier,
    ) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = page, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item { NotificationPrompt() }
            items(products) { product -> ProductCard(product, state.events.filter { it.provider == product }, now) }
            item {
                val status = when {
                    state.failed -> "No tracker could be reached. Pull down to try again."
                    state.lastCheck == null -> "Checking…"
                    else -> "Checked ${ago(state.lastCheck, now)} with ${state.working} of ${Core.feeds.size} trackers. " +
                        "Pull down to check again."
                }
                Text(status, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

// Android's own functions use the phone's language, which does not fit into English sentences.
private fun ago(time: Long, now: Long): String {
    val (count, unit) = when (val past = now - time) {
        in Long.MIN_VALUE..<DateUtils.MINUTE_IN_MILLIS -> return "just now"
        in 0..<DateUtils.HOUR_IN_MILLIS -> past / DateUtils.MINUTE_IN_MILLIS to "minute"
        in 0..<DateUtils.DAY_IN_MILLIS -> past / DateUtils.HOUR_IN_MILLIS to "hour"
        in 0..<DateUtils.WEEK_IN_MILLIS -> past / DateUtils.DAY_IN_MILLIS to "day"
        else -> return date(time, "MMMM d")
    }
    return "$count $unit${if (count == 1L) "" else "s"} ago"
}

private fun Context.dateTime(time: Long): String =
    date(time, "MMM d") + format(time, if (DateFormat.is24HourFormat(this)) ", HH:mm" else ", h:mm a")

/** With the year if it is another one. */
private fun date(time: Long, pattern: String): String {
    val sameYear = format(time, "yyyy") == format(System.currentTimeMillis(), "yyyy")
    return format(time, if (sameYear) pattern else "$pattern, yyyy")
}

private fun format(time: Long, pattern: String): String = SimpleDateFormat(pattern, Locale.ENGLISH).format(Date(time))

@Composable
private fun Panel(content: @Composable ColumnScope.() -> Unit) {
    val color = if (isSystemInDarkTheme()) Color(0xFF1A1F2B) else Color.White
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = color), content = content)
}

@Composable
private fun ProductCard(product: String, events: List<Event>, now: Long) = Panel {
    val context = LocalContext.current
    val latest = events.firstOrNull { it.kind == "reset" || it.kind == "saved" }
    Column(Modifier.padding(16.dp).semantics(mergeDescendants = true) {}) {
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        Text(product, color = quiet, style = MaterialTheme.typography.titleSmall)
        if (latest == null) {
            Text("No reset on record", style = MaterialTheme.typography.titleLarge)
        } else {
            Text(ago(latest.date, now), style = MaterialTheme.typography.headlineMedium)
            val what = if (latest.kind == "saved") "Last reset, one to use when you like" else "Last reset"
            Text(what, color = quiet, style = MaterialTheme.typography.bodySmall)
        }
    }
    // A promise is only of interest until the reset lands.
    val promise = events.firstOrNull()?.takeIf { it.kind == "announced" && now - it.date < 3 * DateUtils.DAY_IN_MILLIS }
    if (promise != null) LinkRow("A reset is on the way", null, promise.url)
    events.filter { it.listedUntil != null && it.listedUntil > now }.sortedBy { it.listedUntil }.forEach { saved ->
        val name = saved.part?.let { "Saved $it reset" } ?: "Saved reset"
        val plans = saved.scope?.let { "For $it" }
        if (saved.usableUntil != null) {
            val what = if (saved.somePlans) "some plans until" else "use it by"
            LinkRow("$name: $what ${context.dateTime(saved.usableUntil)}", plans, saved.url)
        } else {
            val detail = listOfNotNull(plans, "See your usage settings for the deadline").joinToString("\n")
            LinkRow("$name from ${date(saved.date, "MMM d")}", detail, saved.url)
        }
    }
    if (latest?.url != null) LinkRow("Read the announcement", null, latest.url)
}

@Composable
private fun LinkRow(text: String, detail: String?, url: String?) {
    val context = LocalContext.current
    LinkRow(text, detail, enabled = url != null) { context.open(url) }
}

@Composable
private fun LinkRow(text: String, detail: String?, enabled: Boolean = true, click: () -> Unit) {
    HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
    Column(
        Modifier.fillMaxWidth().clickable(enabled = enabled, role = Role.Button, onClick = click)
            .heightIn(min = 48.dp).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        val color = if (enabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
        Text(text, color = color, style = MaterialTheme.typography.bodyLarge)
        if (detail != null) {
            Text(detail, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
    }
}

private fun Context.open(url: String?) {
    if (url != null) launch(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
}

private fun Context.launch(intent: Intent) {
    try {
        startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        // Nothing on this phone can open it.
    }
}

@Composable
private fun History(events: List<Event>, modifier: Modifier) {
    val context = LocalContext.current
    var product by rememberSaveable { mutableStateOf<String?>(null) }
    Column(modifier) {
        Row(
            Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            FilterChip(product == null, { product = null }, { Text("All") })
            products.forEach { name -> FilterChip(product == name, { product = name }, { Text(name) }) }
        }
        val shown = events.filter { product == null || it.provider == product }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = page, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (shown.isEmpty()) item { Text("No resets yet") }
            items(shown, key = { it.id }) { event ->
                Panel {
                    Column(
                        Modifier.fillMaxWidth().clickable(enabled = event.url != null, role = Role.Button) { context.open(event.url) }
                            .padding(16.dp),
                        Arrangement.spacedBy(4.dp),
                    ) {
                        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                        Text(event.headline, style = MaterialTheme.typography.titleMedium)
                        Text(context.dateTime(event.date), color = quiet, style = MaterialTheme.typography.bodyMedium)
                        event.scope?.let { Text("For $it", style = MaterialTheme.typography.bodyMedium) }
                        if (event.text.isNotEmpty()) {
                            Text(event.text, maxLines = 4, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                        }
                        Text("via ${event.source}", color = quiet, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsPage(settings: Settings, change: (Settings) -> Unit, modifier: Modifier) {
    val context = LocalContext.current
    LazyColumn(modifier, contentPadding = page, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item { NotificationPrompt() }
        item {
            Section("Notify me about") {
                Toggle("Claude Code", settings.claude) { change(settings.copy(claude = it)) }
                Toggle("Codex", settings.codex) { change(settings.copy(codex = it)) }
                Toggle("Antigravity", settings.antigravity) { change(settings.copy(antigravity = it)) }
                Toggle("Resets announced in advance", settings.announced) { change(settings.copy(announced = it)) }
                Toggle("Limit & promo updates", settings.limitChanges) { change(settings.copy(limitChanges = it)) }
            }
            Note("Android checks about every 15 minutes if you open the app often, and as rarely as once a day if you have not opened it for a week. A notification can therefore arrive late. Opening the app checks at once.")
        }
        item {
            Section("Notifications") {
                LinkRow("Sound and appearance", "Silent unless you choose a sound") {
                    context.launch(
                        Intent(AndroidSettings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                            .putExtra(AndroidSettings.EXTRA_APP_PACKAGE, context.packageName)
                            .putExtra(AndroidSettings.EXTRA_CHANNEL_ID, Notifier.CHANNEL),
                    )
                }
                // Before Android 12 there is no single page for this.
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    LinkRow(
                        "Keep checking when I rarely open the app",
                        "On the next page, set battery use to Unrestricted and turn off managing or pausing the app if unused",
                    ) {
                        context.launch(
                            Intent(AndroidSettings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
                        )
                    }
                }
            }
        }
        item {
            Section("Where the news comes from") {
                Core.feeds.mapNotNull { Uri.parse(it).host }.forEach { LinkRow(it, null, "https://$it/") }
            }
            Note("Independent trackers do most of the work. Reset Bell is not affiliated with them, or with Anthropic, OpenAI or Google.")
        }
        item {
            Section("About") {
                LinkRow("Privacy policy", null, "https://github.com/eric-rolph/reset-bell/blob/main/PRIVACY.md")
                LinkRow("Source code and help", null, "https://github.com/eric-rolph/reset-bell")
                LinkRow("Open-source licenses", null, "https://github.com/eric-rolph/reset-bell/blob/main/THIRD-PARTY-LICENSES.txt")
            }
        }
    }
}

@Composable
private fun Section(title: String, content: @Composable ColumnScope.() -> Unit) = Panel {
    Text(title, Modifier.padding(16.dp).semantics { heading() }, style = MaterialTheme.typography.titleMedium)
    content()
}

@Composable
private fun Note(text: String) = Text(
    text, Modifier.padding(top = 8.dp),
    color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall,
)

@Composable
private fun Toggle(name: String, on: Boolean, change: (Boolean) -> Unit) = Row(
    Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = change)
        .heightIn(min = 56.dp).padding(horizontal = 16.dp),
    Arrangement.SpaceBetween,
    Alignment.CenterVertically,
) {
    Text(name, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
    Switch(on, onCheckedChange = null)
}

/** Asks for permission only when tapped, and disappears once notifications are on. */
@Composable
private fun NotificationPrompt() {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(Notifier.enabled(context)) }
    var refused by rememberSaveable { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        refused = !granted
        enabled = Notifier.enabled(context)
    }
    LifecycleResumeEffect(Unit) {
        enabled = Notifier.enabled(context)
        onPauseOrDispose {}
    }
    if (enabled) return
    // If the app has the permission, the user has switched off the notifications in some other way.
    val canAsk = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !refused &&
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    Button(
        onClick = {
            if (canAsk) {
                ask.launch(Manifest.permission.POST_NOTIFICATIONS)
            } else {
                context.launch(
                    Intent(AndroidSettings.ACTION_APP_NOTIFICATION_SETTINGS)
                        .putExtra(AndroidSettings.EXTRA_APP_PACKAGE, context.packageName),
                )
            }
        },
        modifier = Modifier.fillMaxWidth(),
    ) { Text(if (canAsk) "Turn on notifications" else "Allow notifications in Settings") }
}
