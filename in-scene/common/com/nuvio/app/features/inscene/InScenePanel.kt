package com.nuvio.app.features.inscene

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import com.nuvio.app.core.ui.nuvio
import com.nuvio.app.features.player.PlayerGlassTint
import com.nuvio.app.features.player.playerLiquidGlass
import nuvio.composeapp.generated.resources.*
import org.jetbrains.compose.resources.stringResource

private val SwipeToClose = 48.dp

/** What the viewer is correcting: this person, as listed at this moment. */
private data class InSceneFix(val person: Int, val positionMs: Long)

/** A small card at the right edge. The video keeps playing and the list follows it. Swipe it right to close it. */
@Composable
internal fun InScenePanel(
    visible: Boolean,
    timeline: InSceneTimeline,
    status: InSceneStatus,
    positionMs: Long,
    voiceCast: List<InScenePerson>,
    onFix: (positionMs: Long, person: Int, actual: Int?) -> Unit,
    onTouch: () -> Unit,
    onFixingChange: (Boolean) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var fixing by remember(visible) { mutableStateOf<InSceneFix?>(null) }
    val current = fixing
    val touched by rememberUpdatedState(onTouch)
    val close by rememberUpdatedState(onClose)
    LaunchedEffect(current != null) { onFixingChange(current != null) }
    BoxWithConstraints(modifier.fillMaxSize()) {
        val panelWidth = (maxWidth * 0.27f).coerceIn(190.dp, 240.dp)
        val panelHeight = maxHeight * 0.56f
        AnimatedVisibility(
            visible = visible,
            enter = fadeIn(tween(180)) + slideInHorizontally(tween(220)) { it / 3 },
            exit = fadeOut(tween(350)),
            modifier = Modifier
                .align(Alignment.CenterEnd)
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.End))
                .padding(end = 12.dp),
        ) {
            Column(
                modifier = Modifier
                    .width(panelWidth)
                    .heightIn(max = panelHeight)
                    .playerLiquidGlass(
                        isControl = false,
                        shape = RoundedCornerShape(16.dp),
                        blurRadius = 24.dp,
                        refractionHeight = 10.dp,
                        refractionAmount = 18.dp,
                        tint = PlayerGlassTint,
                        fallback = MaterialTheme.nuvio.colors.surfaceElevated,
                        backdropOpacity = 1f,
                    )
                    // Taps on the card don't reach the player's own gestures underneath.
                    .clickable(remember { MutableInteractionSource() }, indication = null, onClick = {})
                    .pointerInput(Unit) {
                        awaitPointerEventScope {
                            // Only watches: every touch restarts the fade timer.
                            while (true) {
                                awaitPointerEvent(PointerEventPass.Initial)
                                touched()
                            }
                        }
                    }
                    .pointerInput(Unit) {
                        var moved = 0f
                        detectHorizontalDragGestures(
                            onDragStart = { moved = 0f },
                            onDragEnd = { if (moved > SwipeToClose.toPx()) close() },
                        ) { change, amount ->
                            change.consume()
                            moved += amount
                        }
                    }
                    .padding(start = 12.dp, end = 4.dp, bottom = 8.dp),
            ) {
                Header(
                    title = current?.let { fix ->
                        stringResource(Res.string.in_scene_fix_title, timeline.people.getOrNull(fix.person)?.name.orEmpty())
                    } ?: stringResource(
                        if (status == InSceneStatus.VoiceCast) Res.string.in_scene_voice_cast else Res.string.in_scene,
                    ),
                    onClose = { if (current != null) fixing = null else onClose() },
                )
                if (status == InSceneStatus.VoiceCast) {
                    LazyColumn { items(voiceCast) { PersonRow(it, onClick = null) } }
                } else if (current == null) {
                    PeopleHere(timeline, status, positionMs) { person -> fixing = InSceneFix(person, positionMs) }
                } else {
                    FixList(timeline, current.person) { actual ->
                        onFix(current.positionMs, current.person, actual)
                        fixing = null
                    }
                }
            }
        }
    }
}

@Composable
private fun Header(title: String, onClose: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            text = title,
            modifier = Modifier.weight(1f),
            color = MaterialTheme.nuvio.colors.textPrimary,
            style = MaterialTheme.typography.titleSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Box(
            modifier = Modifier.size(44.dp).clip(CircleShape).clickable(onClick = onClose),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = Icons.Rounded.Close,
                contentDescription = stringResource(Res.string.action_close),
                tint = MaterialTheme.nuvio.colors.textSecondary,
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

@Composable
private fun PeopleHere(timeline: InSceneTimeline, status: InSceneStatus, positionMs: Long, onPersonClick: (Int) -> Unit) {
    val people = timeline.peopleAt(positionMs)
    if (people.isEmpty()) {
        Note(
            stringResource(
                when {
                    status == InSceneStatus.NoCast -> Res.string.in_scene_no_cast
                    status == InSceneStatus.Failed -> Res.string.in_scene_failed
                    status == InSceneStatus.DownloadingModels -> Res.string.in_scene_downloading
                    timeline.hasLookedAt(positionMs) -> Res.string.in_scene_nobody
                    status == InSceneStatus.Starting -> Res.string.in_scene_starting
                    status == InSceneStatus.Resting -> Res.string.in_scene_resting
                    else -> Res.string.in_scene_looking
                },
            ),
        )
        return
    }
    LazyColumn {
        items(people, key = { it }) { person ->
            PersonRow(timeline.people[person], Modifier.animateItem(), fixable = true) { onPersonClick(person) }
        }
    }
}

@Composable
private fun FixList(timeline: InSceneTimeline, wrong: Int, onChoose: (Int?) -> Unit) {
    LazyColumn {
        item(key = "nobody") {
            PersonRow(InScenePerson(stringResource(Res.string.in_scene_fix_nobody))) { onChoose(null) }
        }
        items(timeline.people.indices.filter { it != wrong }, key = { it }) { person ->
            PersonRow(timeline.people[person]) { onChoose(person) }
        }
    }
}

@Composable
private fun Note(text: String) {
    Text(
        text = text,
        modifier = Modifier.padding(end = 6.dp),
        color = MaterialTheme.nuvio.colors.textSecondary,
        style = MaterialTheme.typography.bodySmall,
    )
}

@Composable
private fun PersonRow(
    person: InScenePerson,
    modifier: Modifier = Modifier,
    fixable: Boolean = false,
    onClick: (() -> Unit)?,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            modifier = Modifier.size(36.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.10f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Rounded.Person, contentDescription = null, tint = Color.White.copy(alpha = 0.5f))
            AsyncImage(
                model = person.photo?.replace("/h632/", "/w185/"),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                alignment = Alignment.TopCenter,
                modifier = Modifier.fillMaxSize(),
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                text = person.name,
                color = MaterialTheme.nuvio.colors.textPrimary,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            person.role?.let { role ->
                Text(
                    text = role,
                    color = MaterialTheme.nuvio.colors.textSecondary,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (fixable) {
            Icon(
                imageVector = Icons.Rounded.Edit,
                contentDescription = stringResource(Res.string.in_scene_fix_hint),
                tint = MaterialTheme.nuvio.colors.textSecondary.copy(alpha = 0.6f),
                modifier = Modifier.padding(end = 10.dp).size(14.dp),
            )
        }
    }
}
