package com.nuvio.app.features.inscene

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

internal object InSceneSettings {
    private const val EnabledKey = "in_scene_enabled"

    var enabled by mutableStateOf(InScenePlatform.supported && InScenePlatform.loadFlag(EnabledKey, true))
        private set

    fun changeEnabled(value: Boolean) {
        enabled = value
        InScenePlatform.saveFlag(EnabledKey, value)
    }
}
