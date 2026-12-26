//! The lines that tell the way from the pen to the screen (see `stroke_lag.rs` and
//! `touch_ring.rs`) are the same in every build people run: looked for in the sources and the
//! build's settings, as no test can build a release itself.

/// Every build people run logs the same lines (the user, 12-18: releases, nightlies and debug
/// builds alike, on every platform): nothing of the lines of the way from the pen to the screen
/// is behind a debug build's switch, in the core or in the apps' code reaching it; the core every
/// app carries is built for release in debug builds too (the Android app's for both
/// interfaces, the iPad's); the core's log takes these lines in at its level; and the Android
/// release's shrinking keeps the bindings the Kotlin side reaches the core through (the touches,
/// the crash's and the thread's waits' log calls).
#[test]
fn every_build_logs_the_same_lines() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| {
        std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}")).replace("\r\n", "\n")
    };
    // (the code outside each file's tests)
    let code = |path: &str| {
        let text = read(path);
        text.split("#[cfg(test)]\nmod tests").next().unwrap_or_default().to_owned()
    };
    for path in [
        "crates/core/src/stroke_lag.rs",
        "crates/core/src/touch_ring.rs",
        "crates/core/src/frame_loop.rs",
        "crates/core/src/touch/mail.rs",
        "crates/core/src/window.rs",
        "crates/core/src/layer.rs",
        "crates/core/src/render.rs",
        "crates/core/src/held.rs",
        "crates/core/src/watch_notes.rs",
    ] {
        let code = code(path);
        for gate in ["debug_assertions", "cfg(debug", "feature = \"debug"] {
            assert!(!code.contains(gate), "{path} has {gate}");
        }
    }
    let lines = code("crates/core/src/stroke_lag.rs");
    assert!(lines.contains("log::info!(target: \"strokes\", \"{line}\")"));
    assert!(lines.contains("; event to app ") && lines.contains("; pen to screen "));
    assert!(code("crates/core/src/touch_ring.rs").contains("log::info!(target: \"touches\""));
    // the core's log takes `info` lines, on Android (and so into the log's file) and the iPad
    assert!(read("crates/core/src/device.rs").contains("with_max_level(log::LevelFilter::Info)"));
    assert!(read("crates/core/src/app_log.rs").contains("log::set_max_level(log::LevelFilter::Info)"));
    // built for release whatever the app's build: Android (both interfaces), the iPad
    let gradle = read("android/app/build.gradle.kts");
    assert!(gradle.contains("\"build\", \"--release\""), "the Android app's core built for release");
    assert!(read("ios/build-rust.sh").contains("cargo rustc --locked --release"), "the iPad's core");
    let release = read(".github/workflows/release.yml");
    assert!(release.contains(":app:assembleFullRelease") && release.contains(":app:assembleMiniRelease"));
    assert!(!release.contains("debug-assertions") && !release.contains("RUSTFLAGS"), "release.yml's flags");
    // the Android release's shrinking keeps the bindings (and JNA, which finds them)
    let rules = read("android/app/proguard-rules.pro");
    assert!(rules.contains("-keep class hex.vncvltvred.menrva.core.** { *; }"), "{rules}");
    assert!(rules.contains("-keep class com.sun.jna.** { *; }"), "{rules}");
    assert!(
        gradle.contains(
            "proguardFiles(getDefaultProguardFile(\"proguard-android-optimize.txt\"), \"proguard-rules.pro\")"
        )
    );
    // nothing on the apps' side that reaches the core's lines is for debug builds alone
    for path in [
        "android/app/src/main/java/hex/vncvltvred/menrva/canvas/CanvasSurfaceView.kt",
        "android/app/src/main/java/hex/vncvltvred/menrva/canvas/PenLean.kt",
        "android/app/src/main/java/hex/vncvltvred/menrva/AppLog.kt",
        "android/app/src/main/java/hex/vncvltvred/menrva/MainThreadWatch.kt",
        "pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini/PocketCanvasView.kt",
    ] {
        assert!(!read(path).contains("BuildConfig.DEBUG"), "{path}");
    }
    for path in ["ios/Menrva/CanvasView.swift", "ios/Menrva/AppLog.swift"] {
        assert!(!read(path).contains("#if DEBUG"), "{path}");
    }
    // the touches' times are the platform's events' own: Android's `MotionEvent` times (on the
    // uptime clock the core reads), the iPad's `UITouch` times
    assert!(
        read("android/app/src/main/java/hex/vncvltvred/menrva/canvas/PenLean.kt")
            .contains("e.eventTime.toDouble()")
    );
    assert!(read("ios/Menrva/CanvasView.swift").contains("timeMs: touch.timestamp * 1000"));
}

/// Application IDs, the generated Kotlin namespace and native JNI name are deliberately distinct
/// from plugin IDs. Mini shares the application's NativeWindows class, not its installed ID.
#[test]
fn android_native_namespace_and_ids_are_a_single_contract() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    let config = read("crates/core/uniffi.toml");
    assert!(config.contains("package_name = \"hex.vncvltvred.menrva.core\""));
    assert!(config.contains("cdylib_name = \"menrva_core\""));
    let gradle = read("android/app/build.gradle.kts");
    assert!(gradle.contains("namespace = \"hex.vncvltvred.menrva\""));
    assert!(gradle.contains("applicationId = \"hex.vncvltvred.menrva\""));
    assert!(gradle.contains("applicationId = \"hex.vncvltvred.menrva.mini\""));
    let mini = read("pocket/android/ui/build.gradle.kts");
    assert!(mini.contains("namespace = \"hex.vncvltvred.menrva.mini\""));
    let shared = read("pocket/android/core/build.gradle.kts");
    assert!(shared.contains("hex/vncvltvred/menrva/canvas/NativeWindows.kt"));
    let native = read("android/app/src/main/java/hex/vncvltvred/menrva/canvas/NativeWindows.kt");
    assert!(native.lines().any(|line| line.trim() == "package hex.vncvltvred.menrva.canvas"));
    assert!(native.contains("System.loadLibrary(\"menrva_core\")"));
    assert!(native.contains("@JvmStatic external fun acquire(surface: Surface): Long"));
    assert!(native.contains("@JvmStatic external fun release(id: Long)"));
    let window = read("crates/core/src/window.rs");
    for method in ["acquire", "release"] {
        let name = format!("pub extern \"system\" fn Java_hex_vncvltvred_menrva_canvas_NativeWindows_{method}(");
        assert_eq!(window.matches(&name).count(), 1, "{name}");
    }
    assert!(!window.contains("Java_io_github_artcraftandroid_procraft_canvas_NativeWindows_"));
    for path in ["android/app/proguard-rules.pro", "pocket/android/core/consumer-rules.pro"] {
        let rules = read(path);
        assert!(rules.contains("-keep class hex.vncvltvred.menrva.core.** { *; }"), "{path}");
        assert!(rules.contains("-keep class hex.vncvltvred.menrva.canvas.NativeWindows { *; }"), "{path}");
    }
    // A file provider's authority follows the installed ID (and debug suffix), not the namespace.
    let manifest = read("android/app/src/main/AndroidManifest.xml");
    for suffix in [".files", ".minishare", ".drag"] {
        let authority = format!("android:authorities=\"${{applicationId}}{suffix}\"");
        assert!(manifest.contains(&authority), "{authority}");
    }
}
