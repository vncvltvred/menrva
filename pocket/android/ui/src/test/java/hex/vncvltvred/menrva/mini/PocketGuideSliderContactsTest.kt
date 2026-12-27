package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.core.GuideSliderField
import hex.vncvltvred.menrva.core.GuideType
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketGuideSliderContactsTest {
    @Test
    fun oldContactCannotWriteOrFinishAfterChangingKindAndReturning() {
        val owner = GuideSliderContacts()
        val oldReceipt = owner.receipt
        val primary = checkNotNull(owner.begin(oldReceipt, GuideType.GRID, GuideSliderField.OPACITY))
        assertTrue(owner.admits(primary, GuideType.GRID, 0.2f))
        assertFalse(owner.admits(primary, GuideType.SYMMETRY, 0.2f))
        assertFalse(owner.admits(primary, GuideType.GRID, Float.NaN))
        assertTrue(owner.revoke())
        assertFalse(owner.admits(primary, GuideType.SYMMETRY, 0.5f))
        assertFalse(owner.finish(primary))
        assertNull(owner.begin(oldReceipt, GuideType.GRID, GuideSliderField.OPACITY))

        val secondary = checkNotNull(owner.begin(owner.receipt, GuideType.SYMMETRY, GuideSliderField.COLOR))
        assertTrue(owner.admits(secondary, GuideType.SYMMETRY, 0.8f))
        assertTrue(owner.revoke())
        assertFalse(owner.admits(primary, GuideType.GRID, 0.8f))
        assertFalse(owner.admits(secondary, GuideType.GRID, 0.8f))
        assertFalse(owner.finish(secondary))

        val fresh = checkNotNull(owner.begin(owner.receipt, GuideType.GRID, GuideSliderField.GRID_SIZE))
        assertTrue(owner.admits(fresh, GuideType.GRID, 0.7f))
        assertTrue(owner.finish(fresh))
        assertFalse(owner.finish(fresh))
        assertFalse(owner.admits(fresh, GuideType.GRID, 0.5f))
        assertFalse(owner.revoke())
    }

    @Test
    fun delayedDisposalOfAReplacedViewCannotEndTheNewViewsContact() {
        val owner = GuideSliderContacts()
        val (firstView, retiredFirst) = owner.attachView()
        assertFalse(retiredFirst)
        val old = checkNotNull(owner.begin(owner.receipt, GuideType.GRID, GuideSliderField.COLOR))
        val (newView, retiredOld) = owner.attachView()
        assertTrue(retiredOld)
        assertFalse(owner.current(old))
        val fresh = checkNotNull(owner.begin(owner.receipt, GuideType.GRID, GuideSliderField.OPACITY))
        assertFalse(owner.detachView(firstView))
        assertTrue(owner.current(fresh))
        assertTrue(owner.detachView(newView))
        assertFalse(owner.current(fresh))
        assertFalse(owner.finish(fresh))
        assertFalse(owner.detachView(newView))
    }

    @Test
    fun onlyLastCurrentSliderEndsTheGroupAndGridSizeRequiresAGrid() {
        val owner = GuideSliderContacts()
        val receipt = owner.receipt
        assertNull(owner.begin(receipt, GuideType.PERSPECTIVE, GuideSliderField.GRID_SIZE))
        assertNull(owner.begin(receipt, GuideType.SYMMETRY, GuideSliderField.GRID_SIZE))
        val size = checkNotNull(owner.begin(receipt, GuideType.ISOMETRIC, GuideSliderField.GRID_SIZE))
        val thickness = checkNotNull(owner.begin(receipt, GuideType.ISOMETRIC, GuideSliderField.THICKNESS))
        assertFalse(owner.finish(size))
        assertTrue(owner.admits(thickness, GuideType.ISOMETRIC, 0.6f))
        assertTrue(owner.finish(thickness))
        assertFalse(owner.finish(size))
        assertFalse(owner.revoke())
        assertNotNull(owner.begin(owner.receipt, GuideType.PERSPECTIVE, GuideSliderField.OPACITY))
    }
}
