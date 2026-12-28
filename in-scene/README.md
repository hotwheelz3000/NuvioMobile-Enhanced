# In Scene

Shows which actors are on screen while you watch, like Prime Video's X-Ray. iPhone only for now.

- Tap the **In Scene** button in the player for a list that follows the video. Pausing shows it too.
- The card fades after a few seconds. Tap the X to close it sooner.
- Animated titles show the voice cast instead: drawn faces can't be matched with photos.
- Tap a name to fix it. A fix counts for the whole title and is kept.
- Turn it off in Settings → Playback, next to the seek bar thumbnails.

## How it works

1. A few minutes ahead of where you are, it takes a frame every few seconds with the seek bar's frame grabber.
   Videos that can't be opened a second time (torrents, some hosts) use the picture on screen instead, while the
   list is open or the video is paused.
2. The Rust library finds the faces and compares them only with this title's cast photos from TMDB, including an
   episode's guest stars. Matches it is unsure about stay hidden.
3. Results are saved on the phone, so a title is only looked at once. `*.xray.json` uses jellyfin-xray's format.

Nothing is uploaded. It rests when the phone is hot, low on battery, in Low Power Mode, or on mobile data (unless
"Seek Bar Thumbnails on Mobile Data" is on).

## What is where

| Folder | What |
|---|---|
| `rust/` | Finding and naming faces, scenes, the timeline and saving. `cargo test` runs its tests. |
| `common/`, `ios/` | The scanner, the panel, the settings. `unsupported/` is the empty version for other platforms. |
| `scripts/` | Builds the library for iPhone, takes "Enhanced" off the splash, gives the test IPA its own app ID, brings in new Nuvio releases. |

Hooks in Nuvio itself: `InScene(...)` in `PlayerScreenRuntimeUi.kt`, the button in `PlayerControlActions.kt` and
`PlayerToolbarLayout.kt`, `InSceneSettingsRows(...)` in `PlaybackInterfaceSettings.kt`, `lastPositionMs` on the frame
grabber, `screenshotJpeg` on the player, the player's back button moved to the left, and the source folders in `composeApp/build.gradle.kts`. Without the built
library the app compiles as before, without the feature.

## New Nuvio releases

`.github/workflows/in-scene-update.yml`, on the `enhanced` branch, looks for a new Nuvio Enhanced release once a day, merges
it here with `scripts/update-nuvio.sh`, checks that it compiles and starts one build. Each release is tried once.
`nuvio-version` is the release this branch is on.

## Credits

The method, and much of the matching logic, comes from
[jobinlawrance/jellyfin-xray](https://github.com/jobinlawrance/jellyfin-xray) (GPL-3.0). The
[InsightFace](https://github.com/deepinsight/insightface) face models are for non-commercial use only; the app
downloads them the first time and they are not part of this repository. Cast and photos come from TMDB.
