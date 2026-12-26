package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.core.MobileException
import org.junit.Assert.assertEquals
import org.junit.Test

class ModelImportFailureTest {
    private val en = "This model can't be opened."
    private val zh = "无法打开此模型。"

    @Test fun typedCoreReasonRetainsItsLocalizedOperationAndDetail() {
        // Genuine zh-Hans catalog: the separator is FULLWIDTH COLON, not an ASCII colon-space.
        val chinese = "正在打开模型：ZIP 文件中没有模型"
        val english = "opening the model: no model in the zip"
        assertEquals(chinese, modelOpenFailureMessage(MobileException.File(chinese), zh))
        assertEquals(english, modelOpenFailureMessage(MobileException.File(english), en))
    }

    @Test fun authoredColonsBracesAndFullwidthPunctuationRemainLiteral() {
        // A colon-space in an authored name is data, not the boundary of the reason.
        val reasons = listOf(
            "正在打开模型：/模型: 文件/{0}：贴图.png",
            "opening the model: /Models: Draft/{0}: surface.png",
            "provider: {1}：Paint: 01.mtl.",
        )
        for (reason in reasons) {
            assertEquals(reason, modelOpenFailureMessage(MobileException.File(reason), zh))
        }
    }

    @Test fun absentBlankAndGenericFailuresDoNotDuplicateTheFallback() {
        for (failure in listOf(null, IllegalStateException("internal: {0}"), MobileException.File(""), MobileException.File(" \t\n"))) {
            assertEquals(zh, modelOpenFailureMessage(failure, zh))
        }
        assertEquals(en, modelOpenFailureMessage(MobileException.File(en), en))
        assertEquals(zh, modelOpenFailureMessage(MobileException.File(zh), zh))
    }
}
