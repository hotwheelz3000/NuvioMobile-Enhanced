package com.nuvio.app.features.inscene

/** The face models, loaded into memory. Used from one thread at a time. */
internal interface InSceneVision {
    fun close()
}

/** One title's faces and names (the Rust library's Title). Used from one thread at a time. */
internal interface InSceneTitle {
    /** True when the picture shows a face. Throws when it can't be read. */
    fun addPortrait(vision: InSceneVision, person: Int, jpeg: ByteArray): Boolean

    /** How many usable faces the frame shows. Throws when it can't be read. */
    fun addFrame(vision: InSceneVision, timeMs: Long, jpeg: ByteArray): Int

    fun solve()

    /** [person], as listed at [timeMs], is really [actual], or nobody in the cast (null). */
    fun fix(timeMs: Long, person: Int, actual: Int?): Boolean

    fun timelineJson(): String?

    /** The result in jellyfin-xray's file format. */
    fun documentJson(unixSeconds: Long): ByteArray?

    fun save(): ByteArray?

    fun close()
}

internal expect object InScenePlatform {
    /** False where the Rust library isn't built in (Android and the simulator, for now). */
    val supported: Boolean

    /** Throws with the reason when the models can't be used. */
    fun openVision(modelZip: ByteArray): InSceneVision

    fun newTitle(durationMs: Long, peopleJson: String): InSceneTitle?

    fun loadTitle(saved: ByteArray): InSceneTitle?

    fun readFile(name: String): ByteArray?

    fun writeFile(name: String, bytes: ByteArray): Boolean

    /** Keeps the [keep] newest saved titles. */
    fun pruneTitles(keep: Int)

    fun deleteTitles(): Int

    fun loadFlag(key: String, default: Boolean): Boolean

    fun saveFlag(key: String, value: Boolean)
}
