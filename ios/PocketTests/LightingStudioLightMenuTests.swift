import Foundation
import XCTest
@testable import MenrvaMini

final class LightingStudioLightMenuTests: XCTestCase {
    private final class Grab {
        let row: Int
        init(row: Int) { self.row = row }
    }

    func testEqualLookingNewSelectionCannotReceiveOldSettingsOrDismissal() {
        var menu = LightingStudioLightMenu<Grab>()
        let old = Grab(row: 1)
        let fresh = Grab(row: 1)
        var live = old
        var edits = 0
        func edit(_ grab: Grab) {
            if menu.owns(grab), live === grab { edits += 1 }
        }

        menu.show(old) { live === $0 }
        XCTAssertTrue(menu.current === old)
        edit(old)
        XCTAssertEqual(edits, 1)

        live = fresh
        menu.show(fresh) { live === $0 }
        XCTAssertEqual(old.row, fresh.row)
        XCTAssertFalse(menu.owns(old))
        edit(old)
        menu.dismiss(old)
        XCTAssertTrue(menu.current === fresh)
        edit(fresh)
        XCTAssertEqual(edits, 2)
        menu.dismiss(fresh)
        XCTAssertNil(menu.current)
    }

    func testRetiredReleaseDoesNotOpenOrReplaceAnotherExactMenu() {
        var menu = LightingStudioLightMenu<Grab>()
        let old = Grab(row: 1)
        let fresh = Grab(row: 1)
        menu.show(old) { _ in false }
        XCTAssertNil(menu.current)
        menu.show(fresh) { _ in true }
        XCTAssertTrue(menu.owns(fresh))
        menu.show(old) { _ in false }
        menu.dismiss(old)
        XCTAssertTrue(menu.current === fresh)
    }
}
