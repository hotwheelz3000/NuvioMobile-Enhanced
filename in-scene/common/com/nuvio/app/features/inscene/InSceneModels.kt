package com.nuvio.app.features.inscene

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

@Serializable
internal data class InScenePerson(
    val name: String,
    val role: String? = null,
    val tmdbId: String? = null,
    val photo: String? = null,
)

/** A title's cast. Drawn faces can't be matched with photos, so animated titles only get the list. */
internal data class InSceneCredits(val people: List<InScenePerson>, val animated: Boolean)

/** One stretch during which a person is listed. */
@Serializable
internal data class InSceneStay(val person: Int, val start: Long, val end: Long)

/** What the Rust library worked out so far. */
@Serializable
internal data class InSceneTimeline(
    val people: List<InScenePerson> = emptyList(),
    /** Whose picture showed a face: only they can be recognised. */
    val portraits: List<Boolean> = emptyList(),
    val stays: List<InSceneStay> = emptyList(),
    /** The moments looked at, in milliseconds, in order. */
    val frames: List<Long> = emptyList(),
) {
    /** Who to list at [positionMs], in billing order. */
    fun peopleAt(positionMs: Long): List<Int> =
        stays.filter { positionMs >= it.start && positionMs < it.end }.map { it.person }.distinct().sorted()
            .filter { it in people.indices }

    /** Whether a frame close to [positionMs] has been looked at. */
    fun hasLookedAt(positionMs: Long): Boolean = frames.any { it > positionMs - 8_000L && it < positionMs + 4_000L }
}

internal val InSceneJson = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
}

internal object InSceneFiles {
    const val SavedSuffix = ".inscene"
    const val DocumentSuffix = ".xray.json"
    const val Models = "face-models.zip"
}

/** Which movie or episode is playing. */
internal data class InSceneMedia(
    val metaId: String,
    val type: String,
    val season: Int?,
    val episode: Int?,
) {
    val key: String get() = "$type|$metaId|${season ?: ""}|${episode ?: ""}"
}

/** A short, steady file name for a title. Runs of another length may be another cut, so they are kept apart. */
internal fun inSceneFileName(media: InSceneMedia, durationMs: Long): String {
    var hash = -3750763034362895579L
    for (char in "${media.key}|${durationMs / 2_000L}") {
        hash = (hash xor char.code.toLong()) * 1099511628211L
    }
    return hash.toULong().toString(16)
}
