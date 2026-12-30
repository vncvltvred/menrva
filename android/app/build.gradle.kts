import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.Properties
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The Rust half of the app: the `menrva-core` crate (crates/core) in the ProCraft cargo
// workspace, one folder up.
val cargoWorkspaceDir: File = rootDir.parentFile
val rustAbis: List<String> =
    providers.gradleProperty("procraft.abis").getOrElse("arm64-v8a,x86_64").split(',').map { it.trim() }.filter { it.isNotEmpty() }
val minApi = 26

// The app's version: gradle.properties' procraft.version, or the version tag's when the release
// workflow builds a release or a nightly. The version code follows from it (0.0.1-beta → 101,
// 0.0.1-beta.2 → 102, 0.0.1 → 199, 0.1.0-beta → 10001), so a pre-release comes before its release
// and every release before the next version's pre-releases; times ten plus the ABI of a one-ABI
// build (armeabi-v7a 1, arm64-v8a 2, x86_64 3; 0 for several), so each APK of a release has its
// own code. A nightly (<version>-nightly.<YYYYMMDD>.<n>) is named in full, so About and the log say
// which build runs, but keeps its version's code: Android installs an APK over one with the same
// code, so a nightly goes over the release it was built from (and that release back over it), and
// the next release's higher code over it. The core's library is built with the same name
// (PROCRAFT_APP_VERSION).
val appVersion: String = providers.gradleProperty("procraft.version").get()
val appVersionCode: Int = versionCodeOf(appVersion, "procraft.version", "procraft.versionCode")

// Menrva Mini, a distinct installed app starting on the phone interface.
// The internal Mini source directory and canonical build flags now use mini.*.
// Accept old explicit pocket.* flags as a fallback through the naming transition.
val miniVersions = Properties().apply { file("../../mini/android/version.properties").reader().use { load(it) } }
fun miniProperty(name: String): String? {
    val oldName = name.replaceFirst("mini.", "pocket.")
    return providers.gradleProperty(name).orNull
        ?: providers.gradleProperty(oldName).orNull
        ?: miniVersions.getProperty(name)
        ?: miniVersions.getProperty(oldName)
}
val miniVersion: String = requireNotNull(miniProperty("mini.version"))
val miniVersionCode: Int = versionCodeOf(miniVersion, "mini.version", "mini.versionCode", miniProperty("mini.versionCode"))

fun versionCodeOf(
    appVersion: String,
    versionName: String,
    codeName: String,
    listedCode: String? = providers.gradleProperty(codeName).orNull,
): Int = run {
    val released = appVersion.replace(Regex("""-nightly\.\d{8}\.[1-9]\d*$"""), "")
    val m = requireNotNull(Regex("""(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z-]+?(\.(\d+))?)?""").matchEntire(released)) {
        "$versionName $appVersion is not a version like 1.2.3, 1.2.3-beta or 1.2.3-beta.4"
    }
    val (major, minor, patch) = m.groupValues.subList(1, 4).map { it.toInt() }
    val pre = if (m.groupValues[4].isEmpty()) null else m.groupValues[6].toIntOrNull() ?: 1
    require(minor < 100 && patch < 100 && (pre ?: 1) in 1..98) {
        "$versionName $appVersion: minor and patch must be under 100, and a pre-release's number 1 to 98"
    }
    val base = ((major * 100 + minor) * 100 + patch) * 100 + (pre ?: 99)
    listedCode?.let { listed ->
        require(listed.trim().toIntOrNull() == base) {
            "$codeName=$listed, but version $appVersion's is $base (set both before tagging)"
        }
    }
    val abi = when (rustAbis.singleOrNull()) {
        "armeabi-v7a" -> 1
        "arm64-v8a" -> 2
        "x86_64" -> 3
        else -> 0
    }
    base * 10 + abi
}

// The release key, when the build is given one (the release workflow passes it from the
// repository's secrets). Without one a release build is signed with the debug key: it installs,
// but it can't update a published release; or, with -Pprocraft.unsigned=true, not signed at all.
val releaseKeystore: String? = providers.environmentVariable("PROCRAFT_KEYSTORE").orNull
val unsignedRelease: Boolean = providers.gradleProperty("procraft.unsigned").orNull == "true"

/** rustup's `cargo` (Android Studio may not see rustup's PATH), else `cargo` from PATH; `CARGO` overrides. */
val cargoExecutable: String = run {
    val exe = if (System.getProperty("os.name").lowercase().startsWith("windows")) "cargo.exe" else "cargo"
    val rustup = File(System.getProperty("user.home"), ".cargo/bin/$exe")
    providers.environmentVariable("CARGO").orNull ?: if (rustup.isFile) rustup.absolutePath else exe
}

/** Builds `libmenrva_core.so` (release profile) for each ABI with cargo-ndk. */
abstract class CargoNdkBuild : DefaultTask() {
    @get:Inject abstract val execOperations: ExecOperations
    @get:Input abstract val cargo: Property<String>
    @get:Input abstract val workspaceDir: Property<String>
    @get:Input abstract val ndkDir: Property<String>
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val apiLevel: Property<Int>
    @get:Input abstract val appVersion: Property<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun build() {
        val targets = abis.get().flatMap { listOf("-t", it) }
        val out = outputDir.get().asFile.absolutePath
        // the library mustn't hold the paths it was built in (panic locations name source files);
        // the standard library's source goes under the name rustc gives it without the rust-src
        // component (/rustc/<commit>/), as with it installed rustc names the local copy instead
        val cargoHome = System.getenv("CARGO_HOME")?.takeIf { it.isNotBlank() } ?: File(System.getProperty("user.home"), ".cargo").absolutePath
        val commit = rustc("-vV").lineSequence().first { it.startsWith("commit-hash:") }.substringAfter(':').trim()
        val stdSource = File(rustc("--print", "sysroot"), "lib/rustlib/src/rust").absolutePath
        val remap = listOf(
            "--remap-path-prefix=${File(workspaceDir.get()).absolutePath}=/procraft",
            "--remap-path-prefix=$cargoHome=/cargo",
            "--remap-path-prefix=$stdSource=/rustc/$commit/",
        )
        execOperations.exec {
            workingDir(workspaceDir.get())
            environment("ANDROID_NDK_HOME", ndkDir.get())
            environment("PROCRAFT_APP_VERSION", appVersion.get())
            environment("CARGO_ENCODED_RUSTFLAGS", remap.joinToString("\u001f"))
            // never incremental: it splits the code differently, and the library would differ from a release's
            environment("CARGO_INCREMENTAL", "0")
            // from Cargo.lock as it is: a build of the same commit elsewhere (F-Droid's) comes out the same
            commandLine(
                listOf(cargo.get(), "ndk") + targets +
                    listOf("--platform", apiLevel.get().toString(), "-o", out, "build", "--release", "--locked", "-p", "menrva-core", "--lib"),
            )
        }
        // only the app's library ships (cargo-ndk copies any other shared library cargo left)
        File(out).walk().filter { it.isFile && it.name != "libmenrva_core.so" }.forEach { it.delete() }
    }

    /** What `rustc` prints for `args`, run where cargo runs it (the same toolchain). */
    private fun rustc(vararg args: String): String {
        val cargoFile = File(cargo.get())
        val rustc = if (cargoFile.isAbsolute) cargoFile.resolveSibling(cargoFile.name.replace("cargo", "rustc")).path else "rustc"
        val printed = ByteArrayOutputStream()
        execOperations.exec {
            workingDir(workspaceDir.get())
            commandLine(listOf(rustc) + args)
            standardOutput = printed
        }
        return printed.toString().trim()
    }
}

/** Copies the phone interface's own package (not the stand-ins it keeps for the app's classes) for the app to compile. */
abstract class MiniSources : DefaultTask() {
    @get:Inject abstract val files: FileSystemOperations
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val from: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        files.sync {
            from(this@MiniSources.from) { include("hex/vncvltvred/menrva/mini/**") }
            into(outputDir)
        }
    }
}

/** Generates the Kotlin bindings from the library cargo built (UniFFI library mode). */
abstract class UniffiBindgen : DefaultTask() {
    @get:Inject abstract val execOperations: ExecOperations
    @get:Input abstract val cargo: Property<String>
    @get:Input abstract val workspaceDir: Property<String>
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val library: RegularFileProperty
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val generatorSources: ConfigurableFileCollection
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        execOperations.exec {
            workingDir(workspaceDir.get())
            commandLine(
                cargo.get(), "run", "--quiet", "--locked", "-p", "menrva-bindgen", "--",
                "generate", library.get().asFile.absolutePath, "--language", "kotlin", "--out-dir", out.absolutePath, "--no-format",
            )
        }
    }
}

android {
    namespace = "hex.vncvltvred.menrva"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    sourceSets["main"].res.directories.add("src/main/locale-res")
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "hex.vncvltvred.menrva"
        minSdk = minApi
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
        ndk { abiFilters.addAll(rustAbis) }
    }

    // Both downloads carry both interfaces (the full one and the phone's, Mini), from one source:
    // they differ in app ID, name, icon, version and the interface a first start shows
    // (bool/phone_interface_first, src/mini/res)
    flavorDimensions += "edition"
    productFlavors {
        create("full") {
            dimension = "edition"
            isDefault = true
        }
        create("mini") {
            dimension = "edition"
            applicationId = "hex.vncvltvred.menrva.mini"
            versionCode = miniVersionCode
            versionName = miniVersion
        }
    }
    // the phone interface's screens (../mini/android/ui), compiled here with the app rather than
    // as their module: that module compiles its own copies of the app's helpers and the core's
    // bindings, which would be in the app twice. Its code comes in by its package (miniSources
    // below: not its stand-ins for the app's own classes), its resources as they are.
    sourceSets.getByName("main") {
        res.srcDir("../../mini/android/ui/src/main/res")
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = providers.environmentVariable("PROCRAFT_KEYSTORE_PASSWORD").orNull
                keyAlias = providers.environmentVariable("PROCRAFT_KEY_ALIAS").orNull
                keyPassword = providers.environmentVariable("PROCRAFT_KEY_PASSWORD").orNull
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = if (unsignedRelease) null else signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            vcsInfo { include = false }
        }
    }
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    // Robolectric's Android for the Compose touch tests
    testOptions {
        unitTests.isIncludeAndroidResources = true
    }
}

abstract class LocalizedResources : DefaultTask() {
    // The two installed apps need different localized widget brand strings.
    @get:Input abstract val miniEdition: Property<Boolean>
    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun writeResources() {
        outputDir.file("xml/procraft_locales.xml").get().asFile.delete()
        writeWidgetStrings("ar", "آخر عمل فني", "يفتح Menrva على آخر عمل فني عدّلته.")
        writeWidgetStrings(
            "bn",
            "সাম্প্রতিক শিল্পকর্ম",
            "শেষ যে শিল্পকর্মে কাজ করেছিলেন, Menrva সেটি খুলবে।"
        )
        writeWidgetStrings(
            "pt-rBR",
            "Arte recente",
            "Abre o Menrva na última arte em que você trabalhou."
        )
        writeWidgetStrings("de", "Letztes Bild", "Öffnet das zuletzt bearbeitete Bild in Menrva.")
        writeWidgetStrings("es", "Última obra", "Abre en Menrva la última obra que editaste.")
        for (qualifier in listOf("tl", "b+fil")) {
            writeWidgetStrings(qualifier, "Huling gawa", "Binubuksan sa Menrva ang huling gawang in-edit mo.")
        }
        writeWidgetStrings(
            "fr",
            "Dernière création",
            "Ouvre dans Menrva la dernière création sur laquelle vous avez travaillé."
        )
        writeWidgetStrings("hi", "पिछली कलाकृति", "Menrva में पिछली बार संपादित की गई कलाकृति खोलता है।")
        // Older Android versions look for Indonesian resources under "in".
        for (qualifier in listOf("in", "b+id")) {
            writeWidgetStrings(qualifier, "Karya terakhir", "Membuka karya yang terakhir Anda kerjakan di Menrva.")
        }
        writeWidgetStrings("it", "Ultima opera", "Apre in Menrva l\\'ultima opera su cui hai lavorato.")
        writeWidgetStrings("ja", "最近の作品", "Menrvaで最後に編集した作品を開きます。")
        writeWidgetStrings("ko", "최근 작품", "Menrva에서 마지막으로 편집한 작품을 엽니다.")
        writeWidgetStrings("mr", "शेवटची कलाकृती", "Menrva मध्ये तुम्ही शेवटी संपादित केलेली कलाकृती उघडते.")
        writeWidgetStrings("ms", "Karya terakhir", "Membuka karya yang kali terakhir anda sunting dalam Menrva.")
        writeWidgetStrings("b+pa+Guru", "ਆਖਰੀ ਰਚਨਾ", "Menrva ਵਿੱਚ ਪਿਛਲੀ ਵਾਰ ਸੋਧੀ ਰਚਨਾ ਖੋਲ੍ਹਦਾ ਹੈ।")
        writeWidgetStrings("pl", "Ostatnia praca", "Otwiera ostatnią edytowaną pracę w Menrva.")
        writeWidgetStrings("ru", "Последняя работа", "Открывает в Menrva работу, которую вы редактировали последней.")
        writeWidgetStrings("sw", "Mchoro wa mwisho", "Hufungua Menrva kwenye mchoro uliohariri mara ya mwisho.")
        writeWidgetStrings("ta", "அண்மைய படைப்பு", "Menrva இல் கடைசியாகத் திருத்திய படைப்பைத் திறக்கும்.")
        writeWidgetStrings("te", "ఇటీవలి చిత్రం", "మీరు చివరిగా సవరించిన చిత్రాన్ని Menrvaలో తెరుస్తుంది.")
        writeWidgetStrings("th", "ผลงานล่าสุด", "เปิดผลงานที่คุณแก้ไขล่าสุดใน Menrva")
        writeWidgetStrings("tr", "Son çalışma", "Menrva son düzenlediğiniz çalışmayı açar.")
        writeWidgetStrings("uk", "Остання робота", "Відкриває в Menrva роботу, яку ви редагували останньою.")
        writeWidgetStrings("ur", "حالیہ فن پارہ", "Menrva میں وہ فن پارہ کھولتا ہے جس پر آپ نے آخری بار کام کیا تھا۔")
        writeWidgetStrings("vi", "Tác phẩm gần đây", "Mở tác phẩm bạn chỉnh sửa gần nhất trong Menrva.")
        writeWidgetStrings("b+zh+Hans", "最近的作品", "打开 Menrva 中上次编辑的作品。")
        writeWidgetStrings("b+zh+Hant", "最近的作品", "在 Menrva 中開啟上次編輯的作品。")
    }

    private fun writeWidgetStrings(qualifier: String, name: String, description: String) {
        val editionDescription = if (miniEdition.get()) description.replace("Menrva", "Menrva Mini") else description
        val strings = outputDir.file("values-$qualifier/strings.xml").get().asFile
        strings.parentFile.mkdirs()
        strings.writeText(
            """
            <?xml version="1.0" encoding="utf-8"?>
            <resources>
                <string name="widget_recent_name">$name</string>
                <string name="widget_recent_description">$editionDescription</string>
            </resources>
            """.trimIndent() + "\n"
        )
    }
}

// The selected ABI list determines the actual native source and the UniFFI
// input library. Separate ordered groups avoid any stale foreign-ABI output
// when one checkout is used for several releases, debug builds or IDE runs.
// The same native release profile and ProCraft version are deliberately used
// by Full, Mini, Debug and Release. AGP's generated source provider wiring
// carries the dependency to every consumer, rather than copying by filename.
val abiGroup = MessageDigest.getInstance("SHA-256")
    .digest(rustAbis.joinToString(",").toByteArray(Charsets.UTF_8))
    .joinToString("") { "%02x".format(it.toInt() and 0xff) }
val generated = layout.buildDirectory.dir("generated/procraft")

androidComponents {
    // ProCraft's version in both editions: plugins say the oldest ProCraft
    // they run on; Mini's own number must not replace the library version.
    val libraryVersion = appVersion
    val cargoBuild = tasks.register<CargoNdkBuild>("cargoBuildShared") {
        group = "rust"
        description = "Builds libmenrva_core.so for $rustAbis"
        cargo.set(cargoExecutable)
        workspaceDir.set(cargoWorkspaceDir.absolutePath)
        ndkDir.set(androidComponents.sdkComponents.ndkDirectory.map { it.asFile.absolutePath })
        abis.set(rustAbis)
        apiLevel.set(minApi)
        appVersion.set(libraryVersion)
        // Explicit output assignment: AGP's per-variant registration sets a
        // convention, which must not redirect a shared producer.
        outputDir.set(generated.map { it.dir("jni/$abiGroup") })
        // Cargo, not Gradle, knows what changed in the full Rust workspace,
        // its features, target, build scripts, environment and external tools.
        outputs.upToDateWhen { false }
    }
    val bindgen = tasks.register<UniffiBindgen>("uniffiBindgenShared") {
        group = "rust"
        description = "Generates the Kotlin bindings of libmenrva_core.so"
        cargo.set(cargoExecutable)
        workspaceDir.set(cargoWorkspaceDir.absolutePath)
        library.set(cargoBuild.flatMap { it.outputDir.file("${rustAbis.first()}/libmenrva_core.so") })
        // The exact selected library bytes plus the real generator code
        // and locked dependency selection remain binding inputs.
        generatorSources.from(
            fileTree(cargoWorkspaceDir.resolve("android/bindgen")) { include("Cargo.toml", "src/**") },
            cargoWorkspaceDir.resolve("Cargo.toml"),
            cargoWorkspaceDir.resolve("Cargo.lock"),
            cargoWorkspaceDir.resolve("crates/core/uniffi.toml"),
            cargoWorkspaceDir.resolve("crates/core/Cargo.toml"),
        )
        outputDir.set(generated.map { it.dir("bindings/$abiGroup") })
    }
    val miniSources = tasks.register<MiniSources>("miniSourcesShared") {
        description = "Copies the phone interface's sources"
        from.set(rootProject.layout.projectDirectory.dir("../mini/android/ui/src/main/java"))
        outputDir.set(generated.map { it.dir("mini-sources") })
    }
    // The historical task name forwards to the canonical single generator.
    tasks.register("pocketSourcesShared") { dependsOn(miniSources) }
    val localizedFull = tasks.register<LocalizedResources>("localizedResourcesFullShared") {
        miniEdition.set(false)
        outputDir.set(generated.map { it.dir("localized/full") })
    }
    val localizedMini = tasks.register<LocalizedResources>("localizedResourcesMiniShared") {
        miniEdition.set(true)
        outputDir.set(generated.map { it.dir("localized/mini") })
    }
    // Keep the old lifecycle entry point, but never merge one edition's generated
    // names into the other's resource source set.
    tasks.register("localizedResourcesShared") { dependsOn(localizedFull, localizedMini) }
    onVariants { variant ->
        val localized = if (variant.productFlavors.any { it.first == "edition" && it.second == "mini" })
            localizedMini else localizedFull
        variant.sources.java?.addGeneratedSourceDirectory(miniSources, MiniSources::outputDir)
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoBuild, CargoNdkBuild::outputDir)
        variant.sources.java?.addGeneratedSourceDirectory(bindgen, UniffiBindgen::outputDir)
        variant.sources.res?.addGeneratedSourceDirectory(localized, LocalizedResources::outputDir)

        // Keep the prior named entrypoints callable. They are lifecycle
        // aliases, not extra generators scheduled by Android variants.
        val name = variant.name.replaceFirstChar { it.uppercase() }
        tasks.register("cargoBuild$name") { group = "rust"; dependsOn(cargoBuild) }
        tasks.register("uniffiBindgen$name") { group = "rust"; dependsOn(bindgen) }
        tasks.register("miniSources$name") { dependsOn(miniSources) }
        tasks.register("pocketSources$name") { dependsOn(miniSources) }
        tasks.register("localizedResources$name") { dependsOn(localized) }
    }
}

tasks.configureEach {
    if (name.contains("ArtProfile")) enabled = false
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    // the settings page's Language row (AppLanguage.kt)
    implementation(libs.androidx.appcompat)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    // the phone interface follows the app coming to the front and going away
    implementation("androidx.lifecycle:lifecycle-runtime-compose:${libs.versions.lifecycle.get()}")
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.input.motionprediction)
    implementation(libs.androidx.webkit)
    implementation(libs.jna) { artifact { type = "aar" } }
    testImplementation(libs.junit)
    testImplementation(platform(libs.androidx.compose.bom))
    testImplementation(libs.androidx.compose.ui.test.junit4)
    testImplementation(libs.robolectric)
}
