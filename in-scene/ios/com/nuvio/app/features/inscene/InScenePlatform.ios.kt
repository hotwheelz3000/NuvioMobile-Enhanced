@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class, kotlinx.cinterop.BetaInteropApi::class)

package com.nuvio.app.features.inscene

import com.nuvio.app.features.inscene.native.inscene_free
import com.nuvio.app.features.inscene.native.inscene_title_close
import com.nuvio.app.features.inscene.native.inscene_title_document
import com.nuvio.app.features.inscene.native.inscene_title_fix
import com.nuvio.app.features.inscene.native.inscene_title_frame
import com.nuvio.app.features.inscene.native.inscene_title_load
import com.nuvio.app.features.inscene.native.inscene_title_new
import com.nuvio.app.features.inscene.native.inscene_title_portrait
import com.nuvio.app.features.inscene.native.inscene_title_save
import com.nuvio.app.features.inscene.native.inscene_title_solve
import com.nuvio.app.features.inscene.native.inscene_title_timeline
import com.nuvio.app.features.inscene.native.inscene_vision_close
import com.nuvio.app.features.inscene.native.inscene_vision_open
import kotlinx.cinterop.ByteVar
import kotlinx.cinterop.COpaquePointer
import kotlinx.cinterop.CPointer
import kotlinx.cinterop.UByteVar
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.alloc
import kotlinx.cinterop.allocArray
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.readBytes
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.toKString
import kotlinx.cinterop.usePinned
import kotlinx.cinterop.value
import platform.Foundation.NSApplicationSupportDirectory
import platform.Foundation.NSData
import platform.Foundation.NSDate
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileModificationDate
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUserDefaults
import platform.Foundation.NSUserDomainMask
import platform.Foundation.create
import platform.Foundation.dataWithContentsOfFile
import platform.Foundation.timeIntervalSince1970
import platform.Foundation.writeToFile
import platform.posix.memcpy
import platform.posix.size_tVar

private const val ErrorCapacity = 300

/** Runs [work] with the bytes' address, or null for no bytes. */
private inline fun <T> ByteArray.withPointer(work: (CPointer<UByteVar>?, ULong) -> T): T =
    if (isEmpty()) work(null, 0u) else usePinned { work(it.addressOf(0).reinterpret(), size.toULong()) }

/** Copies data the library made, then gives it back to be freed. */
private inline fun takeBytes(make: (CPointer<size_tVar>) -> CPointer<UByteVar>?): ByteArray? = memScoped {
    val length = alloc<size_tVar>()
    length.value = 0u
    val data = make(length.ptr) ?: return null
    val bytes = data.readBytes(length.value.toInt())
    inscene_free(data, length.value)
    bytes
}

private inline fun checked(call: (CPointer<ByteVar>, ULong) -> Int): Int = memScoped {
    val message = allocArray<ByteVar>(ErrorCapacity)
    val result = call(message, ErrorCapacity.toULong())
    if (result < 0) throw IllegalStateException(message.toKString().ifBlank { "unknown error" })
    result
}

private class NativeVision(val handle: COpaquePointer) : InSceneVision {
    override fun close() = inscene_vision_close(handle)
}

private class NativeTitle(private val handle: COpaquePointer) : InSceneTitle {
    override fun addPortrait(vision: InSceneVision, person: Int, jpeg: ByteArray): Boolean =
        checked { message, capacity ->
            jpeg.withPointer { data, size ->
                inscene_title_portrait(handle, (vision as NativeVision).handle, person, data, size, message, capacity)
            }
        } == 1

    override fun addFrame(vision: InSceneVision, timeMs: Long, jpeg: ByteArray): Int =
        checked { message, capacity ->
            jpeg.withPointer { data, size ->
                inscene_title_frame(handle, (vision as NativeVision).handle, timeMs, data, size, message, capacity)
            }
        }

    override fun solve() {
        inscene_title_solve(handle)
    }

    override fun fix(timeMs: Long, person: Int, actual: Int?): Boolean =
        inscene_title_fix(handle, timeMs, person, actual ?: -1) > 0

    override fun timelineJson(): String? = takeBytes { inscene_title_timeline(handle, it) }?.decodeToString()

    override fun documentJson(unixSeconds: Long): ByteArray? =
        takeBytes { inscene_title_document(handle, unixSeconds, it) }

    override fun save(): ByteArray? = takeBytes { inscene_title_save(handle, it) }

    override fun close() = inscene_title_close(handle)
}

/** Files live in Application Support/in-scene, which iOS doesn't clear, so name fixes last. */
internal actual object InScenePlatform {
    actual val supported: Boolean = true

    private val folder: String by lazy {
        val support = NSSearchPathForDirectoriesInDomains(NSApplicationSupportDirectory, NSUserDomainMask, true)
            .firstOrNull() as? String ?: NSTemporaryDirectory()
        val path = "$support/in-scene"
        NSFileManager.defaultManager.createDirectoryAtPath(path, withIntermediateDirectories = true, attributes = null, error = null)
        path
    }

    actual fun openVision(modelZip: ByteArray): InSceneVision = memScoped {
        val message = allocArray<ByteVar>(ErrorCapacity)
        val handle = modelZip.withPointer { data, size ->
            inscene_vision_open(data, size, message, ErrorCapacity.toULong())
        } ?: throw IllegalStateException(message.toKString().ifBlank { "the face models could not be opened" })
        NativeVision(handle)
    }

    actual fun newTitle(durationMs: Long, peopleJson: String): InSceneTitle? =
        peopleJson.encodeToByteArray()
            .withPointer { data, size -> inscene_title_new(durationMs, data, size) }
            ?.let(::NativeTitle)

    actual fun loadTitle(saved: ByteArray): InSceneTitle? =
        saved.withPointer { data, size -> inscene_title_load(data, size) }?.let(::NativeTitle)

    actual fun readFile(name: String): ByteArray? {
        val data = NSData.dataWithContentsOfFile("$folder/$name") ?: return null
        val size = data.length.toInt()
        if (size <= 0) return null
        return ByteArray(size).also { result ->
            result.usePinned { memcpy(it.addressOf(0), data.bytes, data.length) }
        }
    }

    actual fun writeFile(name: String, bytes: ByteArray): Boolean {
        if (bytes.isEmpty()) return false
        val data = bytes.usePinned { NSData.create(bytes = it.addressOf(0), length = bytes.size.toULong()) }
        return data.writeToFile("$folder/$name", atomically = true)
    }

    actual fun pruneTitles(keep: Int) {
        titleFiles().sortedByDescending(::modifiedAt).drop(keep).forEach(::delete)
    }

    actual fun deleteTitles(): Int = titleFiles().onEach(::delete).size

    actual fun loadFlag(key: String, default: Boolean): Boolean {
        val defaults = NSUserDefaults.standardUserDefaults
        return if (defaults.objectForKey(key) == null) default else defaults.boolForKey(key)
    }

    actual fun saveFlag(key: String, value: Boolean) {
        NSUserDefaults.standardUserDefaults.setBool(value, forKey = key)
    }

    private fun titleFiles(): List<String> =
        NSFileManager.defaultManager.contentsOfDirectoryAtPath(folder, error = null)
            ?.mapNotNull { it as? String }
            ?.filter { it.endsWith(InSceneFiles.SavedSuffix) }
            .orEmpty()

    private fun modifiedAt(name: String): Double {
        val attributes = NSFileManager.defaultManager.attributesOfItemAtPath("$folder/$name", error = null)
        return (attributes?.get(NSFileModificationDate) as? NSDate)?.timeIntervalSince1970 ?: 0.0
    }

    private fun delete(name: String) {
        val base = name.removeSuffix(InSceneFiles.SavedSuffix)
        listOf(name, base + InSceneFiles.DocumentSuffix).forEach {
            NSFileManager.defaultManager.removeItemAtPath("$folder/$it", error = null)
        }
    }
}
