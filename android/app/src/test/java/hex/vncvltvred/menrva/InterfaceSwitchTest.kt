package hex.vncvltvred.menrva

import android.app.Application
import android.content.Intent
import android.net.Uri
import hex.vncvltvred.menrva.core.InterfaceChoice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class InterfaceSwitchTest {
    private val context get() = RuntimeEnvironment.getApplication()

    @Test
    fun each_interface_has_its_own_activity() {
        assertEquals(MainActivity::class.java, InterfaceSwitch.activityFor(InterfaceChoice.FULL))
        assertEquals(PocketActivity::class.java, InterfaceSwitch.activityFor(InterfaceChoice.PHONE))
    }

    @Test
    fun prefs_row_is_pocket_or_full_and_only_pocket_leaves_the_full_interface() {
        assertEquals(listOf("Mini", "Full"), InterfaceSwitch.CHOICES)
        assertEquals("Full", InterfaceSwitch.CHOICES[InterfaceSwitch.FULL_ROW])
        assertTrue(InterfaceSwitch.switchPicked(0))
        assertFalse(InterfaceSwitch.switchPicked(InterfaceSwitch.FULL_ROW))
        assertFalse(InterfaceSwitch.switchPicked(2))
        assertFalse(InterfaceSwitch.switchPicked(-1))
    }

    @Test
    fun each_download_starts_on_its_own_interface() {
        // regular ProCraft on the full interface, Menrva Mini (its own app ID) on the phone's
        val pocket = context.packageName.startsWith("hex.vncvltvred.menrva.mini")
        assertEquals(if (pocket) InterfaceChoice.PHONE else InterfaceChoice.FULL, InterfaceSwitch.buildDefault(context))
    }

    @Test
    fun installed_identity_matches_variant_resources_and_provider_namespace() {
        val installed = context.packageName
        val mini = installed == "hex.vncvltvred.menrva.mini" ||
            installed == "hex.vncvltvred.menrva.mini.debug"
        val base = if (mini) "hex.vncvltvred.menrva.mini" else "hex.vncvltvred.menrva"
        assertTrue(installed == base || installed == "$base.debug")
        val brand = if (mini) "Menrva Mini" else "Menrva"
        val label = brand + if (installed.endsWith(".debug")) " Debug" else ""
        assertEquals(label, context.getString(R.string.app_name))
        for (suffix in listOf(".files", ".drag", ".minishare")) {
            val provider = requireNotNull(context.packageManager.resolveContentProvider(installed + suffix, 0))
            assertEquals(installed + suffix, provider.authority)
            assertFalse(provider.exported)
            assertTrue(provider.grantUriPermissions)
        }
        assertNull(context.packageManager.resolveContentProvider(installed + ".pocketshare", 0))
        for (locale in listOf("en", "ar", "fr", "ja")) {
            val config = android.content.res.Configuration(context.resources.configuration)
            config.setLocale(java.util.Locale.forLanguageTag(locale))
            val localized = context.createConfigurationContext(config)
            val description = localized.getString(R.string.widget_recent_description)
            assertTrue(description.contains(brand))
            assertEquals(mini, description.contains("Menrva Mini"))
        }
    }

    @Test
    fun a_switch_brings_the_other_interface_forward_with_the_artwork_open() {
        val i = InterfaceSwitch.intentFor(context, InterfaceChoice.PHONE, null, "/data/artworks/a1")
        assertEquals(PocketActivity::class.java.name, i.component?.className)
        assertEquals("/data/artworks/a1", i.getStringExtra(InterfaceSwitch.OPEN_ARTWORK))
        assertTrue(i.flags and Intent.FLAG_ACTIVITY_CLEAR_TOP != 0)
        assertTrue(i.flags and Intent.FLAG_ACTIVITY_SINGLE_TOP != 0)
        assertNull(i.action)
        assertNull(i.data)
    }

    @Test
    fun a_file_the_app_was_opened_with_comes_in_once() {
        val opened = Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse("content://files/picture.png"), "image/png")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        assertTrue(InterfaceSwitch.askedNow(opened, restored = false))
        // the system ended the app, hours later: the activity is made again with the same intent
        assertFalse(InterfaceSwitch.askedNow(opened, restored = true))
        // left with Back, then started from Recents: the same intent, marked so
        val fromRecents = Intent(opened).addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)
        assertFalse(InterfaceSwitch.askedNow(fromRecents, restored = false))
        assertTrue(InterfaceSwitch.askedNow(null, restored = false))
    }

    @Test
    fun a_file_opened_with_the_app_goes_on_to_the_interface_chosen_readable() {
        val file = Uri.parse("content://files/picture.procreate")
        val opened = Intent(Intent.ACTION_VIEW).setDataAndType(file, "application/octet-stream").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val i = InterfaceSwitch.intentFor(context, InterfaceChoice.PHONE, opened, null)
        assertEquals(Intent.ACTION_VIEW, i.action)
        assertEquals(file, i.data)
        assertEquals("application/octet-stream", i.type)
        assertTrue(i.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)
        assertNull(i.getStringExtra(InterfaceSwitch.OPEN_ARTWORK))
        // a share's file rides in its extras
        val shared = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, file).setType("image/png")
        val j = InterfaceSwitch.intentFor(context, InterfaceChoice.PHONE, shared, null)
        assertEquals(Intent.ACTION_SEND, j.action)
        assertEquals(file, androidx.core.content.IntentCompat.getParcelableExtra(j, Intent.EXTRA_STREAM, Uri::class.java))
    }

    @Test
    fun the_light_interface_is_one_setting_for_both_interfaces() {
        // the full interface's own preferences file and name for it
        val full = context.getSharedPreferences("interface", android.content.Context.MODE_PRIVATE)
        val pocketOwn = context.getSharedPreferences("pocket_interface", android.content.Context.MODE_PRIVATE)
        full.edit().clear().commit()
        pocketOwn.edit().clear().commit()
        assertEquals("interface", hex.vncvltvred.menrva.mini.SHARED_PREFS_FILE)
        // what the phone interface kept alone before holds until set in the shared file
        pocketOwn.edit().putBoolean("light_interface", true).commit()
        assertTrue(hex.vncvltvred.menrva.mini.PocketPrefs(context).lightInterface)
        // set on the full interface: the phone's reads it
        full.edit().putBoolean("light_interface", false).commit()
        assertFalse(hex.vncvltvred.menrva.mini.PocketPrefs(context).lightInterface)
        // set on the phone's: the full one's file holds it
        hex.vncvltvred.menrva.mini.PocketPrefs(context).lightInterface = true
        assertTrue(full.getBoolean("light_interface", false))
    }
}
