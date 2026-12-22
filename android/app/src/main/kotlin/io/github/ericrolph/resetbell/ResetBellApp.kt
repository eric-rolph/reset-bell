package io.github.ericrolph.resetbell

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.util.concurrent.TimeUnit

class ResetBellApp : Application() {
    /** Tests replace it. */
    var checker: Checker by LazyVar { Checker(File(filesDir, "history.json")) { Notifier.show(this, it) } }

    override fun onCreate() {
        super.onCreate()
        Notifier.createChannel(this)
        CheckWorker.schedule(this)
    }
}

private class LazyVar<T : Any>(private val create: () -> T) {
    private var value: T? = null

    @Synchronized
    operator fun getValue(owner: Any?, property: Any?): T = value ?: create().also { value = it }

    @Synchronized
    operator fun setValue(owner: Any?, property: Any?, new: T) {
        value = new
    }
}

object Notifier {
    const val CHANNEL = "resets"

    /** Silent at first. Android lets the user change that, and only the user. */
    fun createChannel(context: Context) {
        val channel = NotificationChannel(CHANNEL, "Resets", NotificationManager.IMPORTANCE_DEFAULT)
        channel.description = "When usage limits are reset"
        channel.setSound(null, null)
        channel.enableVibration(false)
        manager(context).createNotificationChannel(channel)
    }

    fun enabled(context: Context): Boolean = manager(context).areNotificationsEnabled() &&
        manager(context).getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE

    fun show(context: Context, message: Message) {
        val intent = message.url?.let { Intent(Intent.ACTION_VIEW, Uri.parse(it)) }
            ?: Intent(context, MainActivity::class.java)
        val click = PendingIntent.getActivity(
            context, message.tag.hashCode(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_bell)
            .setColor(context.getColor(R.color.navy))
            .setContentTitle(message.title)
            .setContentText(message.body)
            .setStyle(Notification.BigTextStyle().bigText("${message.body}\n${message.footer}"))
            .setContentIntent(click)
            .setAutoCancel(true)
            .build()
        // A newer notification about a product replaces the previous one.
        manager(context).notify(message.tag, 1, notification)
    }

    private fun manager(context: Context) = context.getSystemService(NotificationManager::class.java)
}

/** Android runs it about every 15 minutes, and down to once a day if the user has not opened the app for a week. */
class CheckWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        // Without permission to notify, a check would only cost battery. Opening the app checks anyway.
        if (Notifier.enabled(applicationContext)) (applicationContext as ResetBellApp).checker.check()
        return Result.success()
    }

    companion object {
        const val NAME = "check"

        fun schedule(context: Context) {
            val request = PeriodicWorkRequestBuilder<CheckWorker>(15, TimeUnit.MINUTES)
                .setInitialDelay(15, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            WorkManager.getInstance(context)
                .enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.KEEP, request)
        }
    }
}
