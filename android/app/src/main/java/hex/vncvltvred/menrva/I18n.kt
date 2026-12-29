package hex.vncvltvred.menrva

import android.app.Application
import android.content.Context
import android.content.res.Configuration
import android.os.Build
import androidx.core.app.LocaleManagerCompat
import hex.vncvltvred.menrva.core.configureAppLanguage
import kotlin.properties.ReadOnlyProperty
import kotlin.reflect.KProperty

class ProCraftApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // Select before any model, log policy or renderer can query the GPU.
        GraphicsRecovery.startProcess(this)
        updateLanguage(this, resources.configuration)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        updateLanguage(this, newConfig)
    }
}

@Volatile private var preferred = emptyList<String>()
@Volatile private var messages = emptyMap<String, String>()

/** The core's words for languages (its catalog), a stand-in's in the JVM's tests, which have no core. */
internal var languageCatalog: (List<String>) -> Map<String, String> = { configureAppLanguage(it) }

/**
 * The language picked in the app's settings (Language) before Android 13, as AppCompat keeps it
 * there: read once, then as it is picked. Null until read. From Android 13 the system keeps it and
 * puts it in the app's configuration itself.
 */
@Volatile private var pickedBefore13: List<String>? = null

/**
 * A message's argument slot, `{0}` and on. Both braces escaped: Android's regular expressions
 * refuse a `}` standing alone (the desktop's take it), and an app that made this at its start
 * stopped there on every phone and tablet.
 */
internal val TR_SLOT = Regex("\\{([0-9]+)\\}")

/** A locale list's language tags, none empty. */
private fun tagsOf(locales: androidx.core.os.LocaleListCompat): List<String> =
    locales.toLanguageTags().split(',').map { it.trim() }.filter { it.isNotEmpty() }

/** The language picked for the app (its tags; none: the system's), as Android or AppCompat keeps it. */
internal fun pickedLanguage(context: Context): List<String> =
    runCatching { tagsOf(LocaleManagerCompat.getApplicationLocales(context)) }.getOrDefault(emptyList())

/**
 * The languages the app's words follow: the one picked in its settings or Android's (Settings ›
 * Apps › ProCraft › Language), else the system's own. Not [configuration]'s, but for want of
 * those: before Android 13 AppCompat puts a language picked into the resources the settings page
 * shares with the app, and into the default locale, where it stays after System is picked.
 */
internal fun languageTags(context: Context, configuration: Configuration): List<String> {
    val picked = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
        pickedBefore13 ?: pickedLanguage(context).also { pickedBefore13 = it }
    } else {
        pickedLanguage(context)
    }
    if (picked.isNotEmpty()) return picked
    val system = runCatching { tagsOf(LocaleManagerCompat.getSystemLocales(context)) }.getOrDefault(emptyList())
    if (system.isNotEmpty()) return system
    val locales = configuration.locales
    return List(locales.size()) { locales[it].toLanguageTag() }
}

internal fun updateLanguage(context: Context, configuration: Configuration) {
    val tags = languageTags(context, configuration)
    if (tags == preferred) return
    messages = languageCatalog(tags)
    preferred = tags
}

/**
 * The language [tags] picked in the app's settings (none: System): the words follow at once.
 * Before Android 13 kept here for this run (AppCompat keeps it for the next), from 13 read back
 * from the system, which has it already.
 */
internal fun languagePicked(context: Context, tags: List<String>) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) pickedBefore13 = tags
    updateLanguage(context, context.applicationContext.resources.configuration)
}

/** The languages the words are in now. */
internal fun languageShown(): List<String> = preferred

/** The shared art interface's deliberate title tracking is suitable only
 * for its measured Latin, Cyrillic and Greek scripts, not joined scripts. */
private val UNTRACKED_UI_LANGUAGES = setOf("ar", "fa", "ur", "he", "hi", "mr", "ne", "bn", "pa", "gu", "ta", "te", "kn", "ml", "si", "th", "lo", "km", "my", "ja", "ko", "zh")

internal fun uiScriptTakesTracking(language: String): Boolean {
    val parts = language.substringBefore('.').substringBefore('@').split('-', '_').filter { it.isNotEmpty() }
    val script = parts.drop(1).firstOrNull { it.length == 4 && it.all(Char::isLetter) }
    if (script != null) return script.lowercase() in setOf("latn", "cyrl", "grek")
    return parts.firstOrNull()?.lowercase() !in UNTRACKED_UI_LANGUAGES
}

/**
 * The native catalog takes fallback language entries until explicit
 * English. Use the actual preferred words, not a possibly unrelated
 * activity-resource locale (pre-13 or a mixed fallback catalog). If any
 * possible displayed catalog uses an unmeasured script, conservatively
 * omit tracking across the interface. Never change the actual locale.
 */
internal fun preferredScriptsTakeTracking(tags: List<String>, fallback: String = ""): Boolean {
    for (tag in tags.ifEmpty { listOf(fallback) }) {
        val base = tag.substringBefore('.').substringBefore('@').split('-', '_').firstOrNull()?.lowercase()
        if (base == "en") break
        if (!uiScriptTakesTracking(tag)) return false
    }
    return true
}
internal fun interfaceTakesTracking(fallback: String = ""): Boolean =
    preferredScriptsTakeTracking(languageShown(), fallback)

/**
 * The language an activity's interface was made in. Back in sight with the words in another (one
 * picked in the settings meanwhile, before Android 13, where the system doesn't make the activity
 * again for it), the activity is made again in that one: its model, and the artwork open, stay.
 */
internal class LanguageFollower(private val activity: android.app.Activity) {
    /** The languages the interface was made in. */
    var madeIn = emptyList<String>()
        private set

    /** As the interface is made (onCreate): in the language picked for the app, else the system's. */
    fun made() {
        updateLanguage(activity, activity.resources.configuration)
        madeIn = languageShown()
    }

    /** Back in sight (onRestart): made again if the language changed meanwhile; whether it is. */
    fun backInSight(): Boolean = (languageShown() != madeIn).also { if (it) activity.recreate() }
}

/** Forgets the language as a new run starts without it: the tests' runs. */
internal fun forgetLanguage() {
    pickedBefore13 = null
    preferred = emptyList()
    messages = emptyMap()
}

internal fun tr(source: String): String = messages[source] ?: source

/** The displayed brand is independent of file formats, package names and stored settings. */
internal const val APP_BRAND = "Menrva"
internal fun brandFormatLabel(format: String): String = if (format == "ProCraft") APP_BRAND else format

/** Only for authored brand-bearing UI strings: prefer the new catalog and fall back to
 * the old translated key. Do not change user-authored names or machine-format selectors. */
internal fun brandText(source: String): String =
    (messages[source] ?: messages[source.replace(APP_BRAND, "ProCraft")] ?: source)
        .replace("ProCraft", APP_BRAND)

internal fun message(source: String): String = source

internal fun <T> localized(table: () -> T): ReadOnlyProperty<Any?, T> = object : ReadOnlyProperty<Any?, T> {
    private var cached: Pair<Map<String, String>, T>? = null

    override fun getValue(thisRef: Any?, property: KProperty<*>): T {
        val language = messages
        val previous = cached
        if (previous != null && previous.first === language) return previous.second
        return table().also { cached = language to it }
    }
}

internal fun tr(source: String, vararg args: Any?): String =
    TR_SLOT.replace(tr(source)) { match ->
        val index = match.groupValues[1].toIntOrNull()
        if (index != null && index < args.size) args[index].toString() else match.value
    }
