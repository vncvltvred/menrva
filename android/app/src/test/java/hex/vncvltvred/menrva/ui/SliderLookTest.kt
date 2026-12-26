package hex.vncvltvred.menrva.ui

import androidx.compose.ui.graphics.Color
import hex.vncvltvred.menrva.core.SliderLook
import org.junit.Assert.assertEquals
import org.junit.Test

class SliderLookTest {
    @Test
    fun aPluginsOpacityTakesTheTracksAlphaAndNothingElse() {
        val own = Pc.SliderTrack
        Pc.sliderLook = SliderLook(0.25f, true, null)
        try {
            assertEquals(own.copy(alpha = 0.25f), Pc.SliderTrack)
        } finally {
            Pc.sliderLook = SliderLook(null, null, null)
        }
        // left as the app has it: its own
        assertEquals(own, Pc.SliderTrack)
        Pc.sliderLook = SliderLook(null, true, null)
        try {
            assertEquals(own, Pc.SliderTrack)
        } finally {
            Pc.sliderLook = SliderLook(null, null, null)
        }
    }

    @Test
    fun aPluginsColourTakesTheTracksColourAsOpaqueAsTheyWere() {
        val own = Pc.SliderTrack
        try {
            Pc.sliderLook = SliderLook(null, null, 0xFF8000u)
            assertEquals(Color(0xFFFF8000).copy(alpha = own.alpha), Pc.SliderTrack)
            Pc.sliderLook = SliderLook(0.5f, null, 0x000000u)
            assertEquals(Color.Black.copy(alpha = 0.5f), Pc.SliderTrack)
        } finally {
            Pc.sliderLook = SliderLook(null, null, null)
        }
        assertEquals(own, Pc.SliderTrack)
    }
}
