package com.nuvio.app.features.inscene

internal actual object InScenePlatform {
    actual val supported: Boolean = false
    actual fun openVision(modelZip: ByteArray): InSceneVision = error("In scene is not available here")
    actual fun newTitle(durationMs: Long, peopleJson: String): InSceneTitle? = null
    actual fun loadTitle(saved: ByteArray): InSceneTitle? = null
    actual fun readFile(name: String): ByteArray? = null
    actual fun writeFile(name: String, bytes: ByteArray): Boolean = false
    actual fun pruneTitles(keep: Int) = Unit
    actual fun deleteTitles(): Int = 0
    actual fun loadFlag(key: String, default: Boolean): Boolean = default
    actual fun saveFlag(key: String, value: Boolean) = Unit
}
