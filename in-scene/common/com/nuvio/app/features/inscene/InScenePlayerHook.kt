package com.nuvio.app.features.inscene

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.nuvio.app.features.player.PlayerScreenRuntime
import kotlinx.coroutines.delay

/** Long enough that pausing for a moment, or a seek, doesn't flash the list up. */
private const val ShowAfterPauseMs = 500L

/** The player's In scene button, or null while there is nothing to open. */
internal object InSceneButton {
    var onClick by mutableStateOf<(() -> Unit)?>(null)
        internal set
}

/** The whole feature, as one call from the player's screen. */
@Composable
internal fun PlayerScreenRuntime.InScene(modifier: Modifier = Modifier) {
    val duration = playbackSnapshot.durationMs
    val source = activePlaybackSourceUrl
    if (!InSceneSettings.enabled || isLiveTvPlayback || source.isNullOrBlank() || duration <= 0L) return

    val runtime = this
    val media = InSceneMedia(parentMetaId, parentMetaType, activeSeasonNumber, activeEpisodeNumber)
    val controller = remember(media, source) {
        InSceneController(
            media = media,
            url = source.takeIf { activeTorrentInfoHash == null },
            headers = activeSourceHeaders,
            playback = object : InScenePlayback {
                override val positionMs get() = runtime.playbackSnapshot.positionMs
                override val durationMs get() = runtime.playbackSnapshot.durationMs
                override val isPlaying get() = runtime.playbackSnapshot.isPlaying
                override val isBuffering get() = runtime.playbackSnapshot.isLoading
                override suspend fun screenshot() = runtime.playerController?.screenshotJpeg()
            },
            loadCast = { InSceneCast.load(media, runtime.metaUiState.meta?.takeIf { it.id == media.metaId }?.cast.orEmpty()) },
        )
    }
    var opened by remember { mutableStateOf(false) }
    var openedByPause by remember { mutableStateOf(false) }
    DisposableEffect(controller) {
        InSceneButton.onClick = {
            opened = !(opened || openedByPause)
            openedByPause = false
        }
        onDispose {
            InSceneButton.onClick = null
            controller.close()
        }
    }

    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateFlow.collectAsState()
    val paused = !playbackSnapshot.isPlaying && !playbackSnapshot.isLoading && !playbackSnapshot.isEnded &&
        initialLoadCompleted && !isScrubbingTimeline
    LaunchedEffect(controller, paused) {
        openedByPause = false
        if (paused) {
            delay(ShowAfterPauseMs)
            openedByPause = !opened
        }
    }

    val positionMs = scrubbingPositionMs ?: playbackSnapshot.positionMs
    // Pausing only brings the list up when there is somebody to show; the button always does.
    val wanted = opened || (openedByPause && controller.timeline.peopleAt(positionMs).isNotEmpty())
    val visible = wanted && !isAnyOverlayVisible && !playerControlsLocked && errorMessage == null
    SideEffect {
        controller.appActive = lifecycle.isAtLeast(Lifecycle.State.STARTED)
        controller.panelOpen = opened
    }
    InScenePanel(
        visible = visible,
        timeline = controller.timeline,
        status = controller.status,
        positionMs = positionMs,
        onFix = controller::fix,
        onClose = {
            opened = false
            openedByPause = false
        },
        modifier = modifier,
    )
}
