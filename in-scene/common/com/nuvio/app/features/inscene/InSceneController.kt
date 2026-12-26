package com.nuvio.app.features.inscene

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.nuvio.app.core.logging.InAppLogger
import com.nuvio.app.features.addons.httpRequestRaw
import com.nuvio.app.features.player.PlayerSettingsRepository
import com.nuvio.app.features.player.seekpreview.SeekPreviewFrameSource
import com.nuvio.app.features.player.seekpreview.openSeekPreviewFrameSource
import com.nuvio.app.features.player.seekpreview.seekPreviewBatteryLow
import com.nuvio.app.features.player.seekpreview.seekPreviewLowPowerMode
import com.nuvio.app.features.player.seekpreview.seekPreviewOnWifiOrCable
import com.nuvio.app.features.player.seekpreview.seekPreviewThermalLevel
import kotlin.concurrent.Volatile
import kotlin.coroutines.cancellation.CancellationException
import kotlin.time.Clock
import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.IO
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

internal const val InSceneTag = "Player/InScene"

internal enum class InSceneStatus {
    /** Waiting for the video to settle, or loading the cast. */
    Starting,

    /** Getting the face models, once. */
    DownloadingModels,
    Scanning,

    /** Nobody to recognise: no cast pictures were found. */
    NoCast,

    /** An animated title: the whole voice cast is listed instead. */
    VoiceCast,

    /** Low battery, heat, or the like. What is already known still shows. */
    Resting,
    Failed,
}

/** What the player tells the scanner. Read from a background thread. */
internal interface InScenePlayback {
    val positionMs: Long
    val durationMs: Long
    val isPlaying: Boolean
    val isBuffering: Boolean

    /** The picture on screen, for videos that can't be opened a second time. */
    suspend fun screenshot(): ByteArray?
}

/**
 * Looks at a frame every few seconds, a few minutes ahead of the playhead, and works out who is in it. Results are
 * kept, so each title is only looked at once.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@Stable
internal class InSceneController(
    private val media: InSceneMedia,
    /** Null when the video can't be opened a second time (torrents): then only the screen is looked at. */
    private val url: String?,
    private val headers: Map<String, String>,
    private val playback: InScenePlayback,
    private val loadCast: suspend () -> InSceneCredits,
) {
    // Everything that touches the Rust library runs here, one thing at a time.
    private val worker = Dispatchers.IO.limitedParallelism(1)
    private val scope = CoroutineScope(SupervisorJob() + worker)
    private val planner = InScenePlanner()

    private var title: InSceneTitle? = null
    private var vision: InSceneVision? = null
    private var fileName = ""

    @Volatile
    private var source: SeekPreviewFrameSource? = null
    private var sourceFailures = 0
    private var sourceReopened = false
    private var screenOnly = url == null

    private var framesSinceSolve = 0
    private var framesAtSolve = 0
    private var unsaved = false
    private var lastSave = TimeSource.Monotonic.markNow()

    @Volatile
    var appActive = true

    /** The viewer is looking at the list, so the current scene is worth checking even on mobile data. */
    @Volatile
    var panelOpen = false

    var status by mutableStateOf(InSceneStatus.Starting)
        private set
    var timeline by mutableStateOf(InSceneTimeline())
        private set
    var voiceCast by mutableStateOf<List<InScenePerson>>(emptyList())
        private set

    init {
        scope.launch { run() }
    }

    private suspend fun run() {
        try {
            while (playback.durationMs <= 0L) delay(PollMs)
            fileName = inSceneFileName(media, playback.durationMs)
            openSaved()
            settle()
            if (title == null && !openNew()) return
            watch()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Throwable) {
            InAppLogger.error(InSceneTag, "stopped: ${error.message}")
            status = InSceneStatus.Failed
        } finally {
            save()
            title?.close()
            title = null
            vision?.close()
            vision = null
            source?.close()
            source = null
        }
    }

    private fun openSaved() {
        val saved = InScenePlatform.readFile(fileName + InSceneFiles.SavedSuffix) ?: return
        title = InScenePlatform.loadTitle(saved) ?: return
        publish()
        planner.restore(timeline.frames)
        framesAtSolve = timeline.frames.size
        InAppLogger.info(InSceneTag, "opened saved result: ${timeline.frames.size} frames, ${timeline.stays.size} appearances")
    }

    /** The video gets going first. */
    private suspend fun settle() {
        var smoothMs = 0L
        while (smoothMs < SettleMs && !panelOpen) {
            delay(PollMs)
            smoothMs = if (playback.isBuffering || !playback.isPlaying) 0L else smoothMs + PollMs
        }
    }

    private suspend fun openNew(): Boolean {
        while (restReason() != null) rest()
        status = InSceneStatus.Starting
        val credits = loadCast()
        if (credits.animated && credits.people.isNotEmpty()) {
            voiceCast = credits.people
            status = InSceneStatus.VoiceCast
            return false
        }
        val people = credits.people.filter { !it.photo.isNullOrBlank() }
        if (people.isEmpty()) {
            InAppLogger.info(InSceneTag, "no cast pictures for ${media.key}")
            status = InSceneStatus.NoCast
            return false
        }
        val vision = vision()
        val title = InScenePlatform.newTitle(playback.durationMs, InSceneJson.encodeToString(people))
            ?: error("the cast could not be read")
        this.title = title
        var known = 0
        for (batch in people.withIndex().chunked(PortraitsAtOnce)) {
            val pictures = coroutineScope {
                batch.map { (_, person) -> async(Dispatchers.IO) { download(person.photo.orEmpty(), MaxPortraitBytes) } }.awaitAll()
            }
            batch.zip(pictures).forEach { (person, picture) ->
                val found = picture != null && runCatching { title.addPortrait(vision, person.index, picture) }.getOrDefault(false)
                if (found) known++
            }
        }
        InAppLogger.info(InSceneTag, "cast ready: $known of ${people.size} have a usable picture")
        if (known == 0) {
            status = InSceneStatus.NoCast
            return false
        }
        publish()
        return true
    }

    private suspend fun vision(): InSceneVision {
        vision?.let { return it }
        InScenePlatform.readFile(InSceneFiles.Models)?.let { bytes ->
            runCatching { InScenePlatform.openVision(bytes) }
                .onSuccess { opened ->
                    vision = opened
                    return opened
                }
                .onFailure { InAppLogger.warn(InSceneTag, "saved face models not usable: ${it.message}") }
        }
        status = InSceneStatus.DownloadingModels
        val bytes = download(ModelsUrl, MaxModelBytes) ?: error("the face models could not be downloaded")
        // Checks the file's fingerprint too, so only the expected models are ever kept.
        val opened = InScenePlatform.openVision(bytes)
        InScenePlatform.writeFile(InSceneFiles.Models, bytes)
        InAppLogger.info(InSceneTag, "face models downloaded: ${bytes.size / 1024} KB")
        vision = opened
        return opened
    }

    private suspend fun download(address: String, maxBytes: Int): ByteArray? = try {
        val response = httpRequestRaw("GET", address, emptyMap(), "", maxResponseBodyBytes = maxBytes)
        response.bodyBytes.takeIf { response.status in 200..299 && it.isNotEmpty() }
    } catch (error: CancellationException) {
        throw error
    } catch (error: Throwable) {
        InAppLogger.warn(InSceneTag, "download failed: ${error.message}")
        null
    }

    private suspend fun watch() {
        while (scope.isActive) {
            val reason = restReason()
            if (reason != null) {
                rest()
                continue
            }
            val vision = vision()
            status = InSceneStatus.Scanning
            val started = TimeSource.Monotonic.markNow()
            val looked = if (screenOnly) lookAtScreen(vision) else lookAhead(vision)
            if (!looked) {
                solveIfWorthIt(force = framesSinceSolve > 0)
                saveIfDue()
                delay(PollMs)
                continue
            }
            solveIfWorthIt(force = false)
            saveIfDue()
            // Close to the playhead hurry; further ahead leave the phone half idle, or more when it is warm.
            if (timeline.hasLookedAt(playback.positionMs + UrgentMs)) {
                val pause = started.elapsedNow().inWholeMilliseconds * if (seekPreviewThermalLevel() >= 1) 3 else 1
                delay(pause.coerceIn(150L, 5_000L))
            }
        }
    }

    /** Looks at the next frame ahead. False when there is nothing left to do for now. */
    private suspend fun lookAhead(vision: InSceneVision): Boolean {
        val title = title ?: return false
        val address = url ?: return false
        val ahead = if (onMobileData()) MobileAheadMs else AheadMs
        val target = planner.next(playback.positionMs, ahead, playback.durationMs) ?: return false
        val open = source ?: openSeekPreviewFrameSource(address, headers)?.also { source = it }
        val picture = try {
            open?.frameJpeg(target, FrameWidth)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Throwable) {
            InAppLogger.debug(InSceneTag, "no frame at ${target / 1000}s: ${error.message}")
            null
        }
        if (!scope.isActive) return false
        val at = open?.lastPositionMs() ?: target
        planner.done(target, at.takeIf { picture != null })
        if (picture == null) {
            onSourceFailure(open == null)
            return true
        }
        sourceFailures = 0
        see(title, vision, at, picture)
        return true
    }

    private fun onSourceFailure(cannotOpen: Boolean) {
        sourceFailures++
        if (sourceFailures < FailuresBeforeReopen && !cannotOpen) return
        sourceFailures = 0
        source?.close()
        source = null
        if (sourceReopened || cannotOpen) {
            InAppLogger.info(InSceneTag, "this video can't be opened a second time; looking at the screen instead")
            screenOnly = true
        }
        sourceReopened = true
    }

    /** Looks at what is on screen now, while the list is open or the video is paused. */
    private suspend fun lookAtScreen(vision: InSceneVision): Boolean {
        val title = title ?: return false
        if (!panelOpen && playback.isPlaying) return false
        val position = playback.positionMs
        if (planner.next(position, 0L, playback.durationMs) == null) return false
        val picture = playback.screenshot()
        planner.done(position, position.takeIf { picture != null })
        if (picture == null) return false
        see(title, vision, position, picture)
        return true
    }

    private fun see(title: InSceneTitle, vision: InSceneVision, atMs: Long, picture: ByteArray) {
        try {
            title.addFrame(vision, atMs, picture)
            framesSinceSolve++
            unsaved = true
        } catch (error: IllegalStateException) {
            InAppLogger.warn(InSceneTag, "frame at ${atMs / 1000}s skipped: ${error.message}")
        }
    }

    /** Working out who is who takes longer the more there is, so it is done less often as a title fills up. */
    private fun solveIfWorthIt(force: Boolean) {
        if (framesSinceSolve == 0) return
        val needsNow = !timeline.hasLookedAt(playback.positionMs) && framesSinceSolve >= MinFramesToShow
        if (!force && !needsNow && framesSinceSolve < maxOf(4, framesAtSolve / 12)) return
        title?.solve()
        framesAtSolve += framesSinceSolve
        framesSinceSolve = 0
        publish()
    }

    private fun publish() {
        val json = title?.timelineJson() ?: return
        timeline = runCatching { InSceneJson.decodeFromString<InSceneTimeline>(json) }.getOrNull() ?: return
    }

    private fun saveIfDue() {
        if (unsaved && lastSave.elapsedNow().inWholeMilliseconds > SaveEveryMs) save()
    }

    private fun save() {
        val title = title ?: return
        if (!unsaved) return
        unsaved = false
        lastSave = TimeSource.Monotonic.markNow()
        if (framesSinceSolve > 0) title.solve()
        framesSinceSolve = 0
        title.save()?.let { InScenePlatform.writeFile(fileName + InSceneFiles.SavedSuffix, it) }
        title.documentJson(Clock.System.now().epochSeconds)
            ?.let { InScenePlatform.writeFile(fileName + InSceneFiles.DocumentSuffix, it) }
        InScenePlatform.pruneTitles(MaxTitles)
    }

    /** [person], as listed at [positionMs], is really [actual], or nobody in the cast (null). */
    fun fix(positionMs: Long, person: Int, actual: Int?) {
        scope.launch {
            if (title?.fix(positionMs, person, actual) != true) return@launch
            unsaved = true
            publish()
            save()
        }
    }

    private var lastRest: String? = null

    private suspend fun rest() {
        val reason = restReason()
        if (reason != lastRest) {
            lastRest = reason
            InAppLogger.debug(InSceneTag, "waiting: ${reason ?: "no longer"}")
        }
        if (reason != BufferingReason) status = InSceneStatus.Resting
        saveIfDue()
        delay(PollMs)
    }

    private fun restReason(): String? = when {
        !appActive -> "the app is in the background"
        playback.isBuffering -> BufferingReason
        seekPreviewThermalLevel() >= 2 -> "the phone is hot"
        panelOpen -> null
        seekPreviewLowPowerMode() -> "Low Power Mode"
        seekPreviewBatteryLow() -> "low battery"
        !screenOnly && onMobileData() -> "mobile data"
        else -> null
    }

    private fun onMobileData(): Boolean {
        val local = url == null || url.startsWith("file:") || url.startsWith("/")
        return !local && !seekPreviewOnWifiOrCable() && !PlayerSettingsRepository.uiState.value.seekPreviewMobileDataEnabled
    }

    fun close() {
        // Stops a download in progress; the rest is closed by run(), which also saves.
        source?.cancel()
        scope.cancel()
    }

    private companion object {
        const val ModelsUrl = "https://github.com/deepinsight/insightface/releases/download/v0.7/buffalo_sc.zip"
        const val MaxModelBytes = 20 * 1024 * 1024
        const val MaxPortraitBytes = 2 * 1024 * 1024
        const val PortraitsAtOnce = 6
        const val FrameWidth = 1280
        const val AheadMs = 5 * 60_000L
        const val MobileAheadMs = 6_000L
        const val UrgentMs = 20_000L
        const val SettleMs = 8_000L
        const val PollMs = 700L
        const val SaveEveryMs = 60_000L
        const val MinFramesToShow = 2
        const val FailuresBeforeReopen = 4
        const val MaxTitles = 150
        const val BufferingReason = "the video is buffering"
    }
}
