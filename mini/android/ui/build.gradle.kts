import procraft.build.SharedSources

plugins {
    alias(libs.plugins.android.library)
    id("procraft.mini.build")
    alias(libs.plugins.kotlin.compose)
}

// Menrva Mini's phone interface: its screens and their view models, on the core (../core).
// A library, so an app can host it (the app compiles its sources into both of its flavors):
// nothing here may belong to one app (no app ID, launcher, version or signing).
android {
    namespace = "hex.vncvltvred.menrva.mini"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        minSdk = 26
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
}

/**
 * The tablet app's helpers this module compiles too (under android/app/src/main/java), taken by
 * name: what a pointer is (pen, finger, palm) and how a pen leans, how a Reference window reads a
 * picture, the interface's own icons, the plugin store and how a plugin's layers are known, hue, saturation and
 * brightness, how a picture's colours go to a palette, and how an animation becomes a video (its frames turned to the encoder's colours
 * and read back; its warnings go to Mini's own AppLog). Compiled here, where the phone screens use them, as
 * some are internal to the module holding them.
 */
val sharedFromApp = listOf(
    "hex/vncvltvred/menrva/I18n.kt",
    "hex/vncvltvred/menrva/GraphicsRecovery.kt",
    "hex/vncvltvred/menrva/GallerySaveContract.kt",
    "hex/vncvltvred/menrva/canvas/JoinedTouch.kt",
    "hex/vncvltvred/menrva/canvas/PenKeys.kt",
    "hex/vncvltvred/menrva/canvas/PenLean.kt",
    "hex/vncvltvred/menrva/canvas/ReferencePicture.kt",
    "hex/vncvltvred/menrva/canvas/Upright.kt",
    "hex/vncvltvred/menrva/canvas/VideoWriter.kt",
    "hex/vncvltvred/menrva/canvas/VideoFrames.kt",
    "hex/vncvltvred/menrva/canvas/Yuv.kt",
    "hex/vncvltvred/menrva/ui/Icons.kt",
    "hex/vncvltvred/menrva/ui/CanvasSignatureDraft.kt",
    "hex/vncvltvred/menrva/ui/CanvasInfoTextDraft.kt",
    "hex/vncvltvred/menrva/ui/CanvasInfoDisk.kt",
    "hex/vncvltvred/menrva/ui/CameraCapture.kt",
    "hex/vncvltvred/menrva/ui/PalettePick.kt",
    "hex/vncvltvred/menrva/ui/GalleryPick.kt",
    "hex/vncvltvred/menrva/ui/Hsv.kt",
    "hex/vncvltvred/menrva/ui/MaterialCustodyUi.kt",
    "hex/vncvltvred/menrva/ui/GradientScience.kt",
    "hex/vncvltvred/menrva/canvas/KeptSecond.kt",
    "hex/vncvltvred/menrva/canvas/PickReads.kt",
    "hex/vncvltvred/menrva/canvas/PendingBrushes.kt",
    "hex/vncvltvred/menrva/gallery/Palette.kt",
    "hex/vncvltvred/menrva/gallery/InstallationPalettes.kt",
    "hex/vncvltvred/menrva/gallery/PaletteSource.kt",
    "hex/vncvltvred/menrva/gallery/GalleryPaletteInput.kt",
    "hex/vncvltvred/menrva/canvas/PaletteFileImport.kt",
    // the one plugin store both interfaces use, and how plugins reach the system (files, folders, the network)
    "hex/vncvltvred/menrva/canvas/Plugins.kt",
    "hex/vncvltvred/menrva/canvas/SystemFolders.kt",
    "hex/vncvltvred/menrva/canvas/SystemFolderReplacement.kt",
    "hex/vncvltvred/menrva/canvas/AndroidPluginPlatform.kt",
    "hex/vncvltvred/menrva/canvas/PluginFilePicks.kt",
    "hex/vncvltvred/menrva/canvas/PluginFileHands.kt",
    "hex/vncvltvred/menrva/canvas/PluginFileSave.kt",
    // the row of small buttons of a plugin's panel
    "hex/vncvltvred/menrva/ui/PanelButtons.kt",
    // taps on a slider's knob: a double-tap takes it back to its start
    "hex/vncvltvred/menrva/ui/KnobTaps.kt",
    "hex/vncvltvred/menrva/ui/ReferenceGestures.kt",
    // which plugins' settings are unfolded on their cards
    "hex/vncvltvred/menrva/ui/PluginFolds.kt",
    "hex/vncvltvred/menrva/ui/PluginBadges.kt",
    // the picture of a panel a plugin draws itself, and where a ring panel's colours and brushes sit
    "hex/vncvltvred/menrva/ui/DrawnPanel.kt",
    "hex/vncvltvred/menrva/ui/PluginRingPlaces.kt",
    // the WebView of a panel of a plugin's own page
    "hex/vncvltvred/menrva/ui/WebPanel.kt",
    // the plugin store's state (Browse, a plugin's page, its downloads) and its page and README drawn
    "hex/vncvltvred/menrva/canvas/PluginBrowse.kt",
    "hex/vncvltvred/menrva/canvas/StorePictures.kt",
    "hex/vncvltvred/menrva/ui/ReadmeView.kt",
    "hex/vncvltvred/menrva/ui/StorePageUi.kt",
    "hex/vncvltvred/menrva/ui/StoreWindowUi.kt",
    // how what comes, goes and is held moves
    "hex/vncvltvred/menrva/ui/Motion.kt",
    // the strokes' sound a plugin makes, played on a thread of its own
    "hex/vncvltvred/menrva/canvas/StrokeSound.kt",
    // a sound picked for a plugin's file control, read into the one kind the plugins take
    "hex/vncvltvred/menrva/canvas/SoundDecode.kt",
    // the touches on a text being edited
    "hex/vncvltvred/menrva/ui/TextTouches.kt",
    "hex/vncvltvred/menrva/ui/TextNavigation.kt",
    "hex/vncvltvred/menrva/ui/TextStyleScope.kt",
    "hex/vncvltvred/menrva/ui/TextStyleScopeBar.kt",
    // what a selection being made and a transform's nodes show over the canvas
    "hex/vncvltvred/menrva/ui/SelectionMarks.kt",
)

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val shared = tasks.register<SharedSources>("sharedSources$name") {
            description = "Copies the tablet app's helpers the phone interface uses"
            from.set(rootProject.layout.projectDirectory.dir("app/src/main/java"))
            files.set(sharedFromApp)
        }
        variant.sources.java?.addGeneratedSourceDirectory(shared) { it.outputDir }
    }
}

dependencies {
    api(project(":mini-core"))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    // the app's coming to the front and going away, followed from the interface
    implementation("androidx.lifecycle:lifecycle-runtime-compose:${libs.versions.lifecycle.get()}")
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    // a web panel's page put before its own scripts (WebPanel.kt)
    implementation(libs.androidx.webkit)
    testImplementation(libs.junit)
}
