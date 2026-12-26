package com.nuvio.app.features.inscene

import com.nuvio.app.core.logging.InAppLogger
import com.nuvio.app.features.addons.httpGetText
import com.nuvio.app.features.details.MetaPerson
import com.nuvio.app.features.tmdb.TmdbService
import com.nuvio.app.features.tmdb.TmdbSettingsRepository
import com.nuvio.app.features.tmdb.buildTmdbUrl
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** The cast of one movie, or of one episode with its guest stars, in billing order. */
internal object InSceneCast {
    private const val MaxPeople = 60
    private const val PhotoBase = "https://image.tmdb.org/t/p/h632"

    /** Falls back to the cast from the title's own page when TMDB has nothing (or there is no TMDB key). */
    suspend fun load(media: InSceneMedia, fromMeta: List<MetaPerson>): List<InScenePerson> {
        val found = try {
            fromTmdb(media)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Throwable) {
            InAppLogger.warn(InSceneTag, "cast from TMDB failed: ${error.message}")
            emptyList()
        }
        val people = found.ifEmpty {
            fromMeta.map { InScenePerson(it.name, it.role, it.tmdbId?.toString(), it.photo) }
        }
        return people.filter { !it.photo.isNullOrBlank() }.distinctBy { it.tmdbId ?: it.name }.take(MaxPeople)
    }

    private suspend fun fromTmdb(media: InSceneMedia): List<InScenePerson> {
        val apiKey = TmdbSettingsRepository.effectiveApiKey().ifBlank { return emptyList() }
        val id = TmdbService.ensureTmdbId(media.metaId, media.type) ?: return emptyList()
        val endpoints = when {
            media.type == "movie" -> listOf("movie/$id/credits")
            media.season != null && media.episode != null -> listOf(
                "tv/$id/season/${media.season}/episode/${media.episode}/credits",
                "tv/$id/credits",
            )
            else -> listOf("tv/$id/credits")
        }
        for (endpoint in endpoints) {
            val credits = InSceneJson.decodeFromString<Credits>(httpGetText(buildTmdbUrl(endpoint, apiKey)))
            val people = (credits.cast + credits.guestStars).mapNotNull { member ->
                InScenePerson(
                    name = member.name?.trim()?.takeIf(String::isNotBlank) ?: return@mapNotNull null,
                    role = member.character?.trim()?.takeIf(String::isNotBlank),
                    tmdbId = member.id?.toString(),
                    photo = member.photo?.let { PhotoBase + it },
                )
            }
            if (people.isNotEmpty()) return people
        }
        return emptyList()
    }

    @Serializable
    private data class Credits(
        val cast: List<Member> = emptyList(),
        @SerialName("guest_stars") val guestStars: List<Member> = emptyList(),
    )

    @Serializable
    private data class Member(
        val id: Int? = null,
        val name: String? = null,
        val character: String? = null,
        @SerialName("profile_path") val photo: String? = null,
    )
}
