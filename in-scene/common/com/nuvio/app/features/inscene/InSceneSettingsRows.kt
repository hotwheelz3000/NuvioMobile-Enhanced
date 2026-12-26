package com.nuvio.app.features.inscene

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.nuvio.app.features.settings.SettingsGroupDivider
import com.nuvio.app.features.settings.SettingsNavigationRow
import com.nuvio.app.features.settings.SettingsSwitchRow
import nuvio.composeapp.generated.resources.*
import org.jetbrains.compose.resources.stringResource

/** The on/off switch and "clear" row, with the divider above them. */
@Composable
internal fun InSceneSettingsRows(isTablet: Boolean) {
    if (!InScenePlatform.supported) return
    SettingsGroupDivider(isTablet = isTablet)
    SettingsSwitchRow(
        title = stringResource(Res.string.in_scene),
        description = stringResource(Res.string.in_scene_setting_description),
        checked = InSceneSettings.enabled,
        isTablet = isTablet,
        onCheckedChange = InSceneSettings::changeEnabled,
    )
    if (!InSceneSettings.enabled) return
    SettingsGroupDivider(isTablet = isTablet)
    var cleared by remember { mutableStateOf<Int?>(null) }
    SettingsNavigationRow(
        title = stringResource(Res.string.in_scene_clear),
        description = cleared?.let { stringResource(Res.string.in_scene_cleared, it) }
            ?: stringResource(Res.string.in_scene_clear_description),
        isTablet = isTablet,
        onClick = { cleared = InScenePlatform.deleteTitles() },
    )
}
