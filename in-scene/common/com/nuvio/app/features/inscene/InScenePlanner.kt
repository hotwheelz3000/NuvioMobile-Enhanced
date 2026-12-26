package com.nuvio.app.features.inscene

/**
 * Chooses the next moment to look at: every few seconds, from just before the playhead to a few minutes ahead.
 * Pictures come from key frames, so asking for 0:12 can give 0:08. When a file has few of them the steps grow.
 */
internal class InScenePlanner {
    private val covered = ArrayList<Long>()
    private var gapMs = MinGapMs

    fun restore(framesMs: List<Long>) {
        covered.clear()
        covered.addAll(framesMs.sorted())
    }

    /** The next moment to look at within [aheadMs] of [positionMs], or null when all of it is done. */
    fun next(positionMs: Long, aheadMs: Long, durationMs: Long): Long? {
        val end = minOf(positionMs + aheadMs, durationMs - 1_000L)
        var candidate = (positionMs - BehindMs).coerceAtLeast(0L)
        while (candidate <= end) {
            // The latest covered moment that takes care of this one, if any.
            val by = covered.lastOrNull { it <= candidate + SlackMs } ?: return candidate
            if (by <= candidate - gapMs) return candidate
            candidate = maxOf(by + gapMs, candidate + 1L)
        }
        return null
    }

    /** [askedMs] was tried; [gotMs] is the time of the picture that came, or null for none. */
    fun done(askedMs: Long, gotMs: Long?) {
        if (gotMs != null && covered.any { it != askedMs && kotlin.math.abs(it - gotMs) < SameFrameMs }) {
            gapMs = (gapMs + GapStepMs).coerceAtMost(MaxGapMs)
        }
        add(askedMs)
        gotMs?.let(::add)
    }

    private fun add(timeMs: Long) {
        val at = covered.binarySearch(timeMs)
        if (at < 0) covered.add(-at - 1, timeMs)
    }

    private companion object {
        const val MinGapMs = 3_000L
        const val MaxGapMs = 9_000L
        const val GapStepMs = 1_500L
        const val BehindMs = 2_000L
        const val SlackMs = 1_000L
        const val SameFrameMs = 400L
    }
}
