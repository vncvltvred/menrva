import Foundation
import XCTest
@testable import MenrvaMini

final class TextStyleScopeTests: XCTestCase {
    func testWholeRangeCaretAndReversedSelectionUseSameScope() {
        XCTAssertEqual(textStyleScope(length: 0, first: 0, last: 0), .whole)
        XCTAssertEqual(textStyleScope(length: 6, first: 6, last: 0), .whole)
        XCTAssertEqual(textStyleScope(length: 6, first: 4, last: 1), .selection)
        XCTAssertEqual(textStyleScope(length: 6, first: 2, last: 2), .typing)
        XCTAssertEqual(textStyleScope(length: 6, first: 8, last: 9), .typing)
    }

    func testUTF16RangeForMixedText() {
        let count = ("A😀日本語" as NSString).length
        XCTAssertEqual(textStyleScope(length: count, first: 0, last: count), .whole)
        XCTAssertEqual(textStyleScope(length: count, first: 1, last: 3), .selection)
        XCTAssertEqual(textStyleScope(length: count, first: 3, last: 3), .typing)
    }
}
