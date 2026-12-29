import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasInfoTextDraftTests: XCTestCase {
    func testSupplementaryCombiningAndJoinedTextReachesTheScalarBudgetIntact() {
        var draft = CanvasInfoTextDraft("")
        for text in [
            "  " + String(repeating: "a", count: 255) + "🦉x",
            String(repeating: "b", count: 254) + "e\u{301}x",
            String(repeating: "c", count: 253) + "👩\u{200d}🔬x",
            String(repeating: "d", count: 254) + "👩\u{200d}🔬",
            String(repeating: "x", count: 255) + " y"
        ] {
            draft.change(text)
            XCTAssertEqual(Array(draft.text.utf8), Array(text.utf8))
            XCTAssertEqual(draft.edit().map { Array($0.utf8) }, Array(text.utf8))
        }
    }

    func testUntouchedLongLegacyTextAndExactCombiningRepresentationRemainSeparateFromClear() {
        let legacy = "\u{a0}" + String(repeating: "🦉", count: 300) + "  "
        var author = CanvasInfoTextDraft(legacy)
        var name = CanvasInfoTextDraft("e\u{301}")
        let original = name
        XCTAssertEqual(Array(author.text.utf8), Array(legacy.utf8))
        XCTAssertNil(author.edit())
        XCTAssertNil(name.edit())
        name.change("é")
        XCTAssertEqual("e\u{301}", "é") // ordinary String equality is canonically equivalent
        XCTAssertNotEqual(name, original)
        XCTAssertEqual(name.edit().map { Array($0.utf8) }, Array("é".utf8))
        XCTAssertNil(author.edit())
        author.change("")
        XCTAssertEqual(author.edit(), "")
        author.change(legacy)
        XCTAssertNil(author.edit())
        XCTAssertEqual(Array(author.text.utf8), Array(legacy.utf8))
        name.change("e\u{301}")
        XCTAssertEqual(name, original)
        XCTAssertNil(name.edit())
    }
}
