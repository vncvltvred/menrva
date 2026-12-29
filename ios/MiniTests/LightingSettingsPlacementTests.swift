import Foundation
import XCTest
@testable import MenrvaMini

final class LightingSettingsPlacementTests: XCTestCase {
    func testWholeAboveBelowAndBoundedNarrowSettingsFrameIncludesActualArrow() throws {
        let screen = CGSize(width: 600, height: 800)
        let above = try XCTUnwrap(LightingSettingsPlacement(screen: screen, at: CGPoint(x: 300, y: 620), reach: 20))
        XCTAssertTrue(above.above)
        XCTAssertFalse(above.needsScroll)
        XCTAssertEqual(above.frame.maxY, 600)
        XCTAssertEqual(above.bodyHeight, 342)
        let below = try XCTUnwrap(LightingSettingsPlacement(screen: screen, at: CGPoint(x: 300, y: 180), reach: 20))
        XCTAssertFalse(below.above)
        XCTAssertFalse(below.needsScroll)
        XCTAssertEqual(below.frame.minY, 200)
        for size in [CGSize(width: 600, height: 600), CGSize(width: 400, height: 400),
                     CGSize(width: 300, height: 240), CGSize(width: 130, height: 170)] {
            let room = CGRect(x: 12, y: 93, width: size.width - 24, height: size.height - 105)
            for x in [-20, size.width / 2, size.width + 20] {
                for y in [-10, 95, size.height / 2, size.height - 20, size.height + 10] {
                    let p = try XCTUnwrap(LightingSettingsPlacement(screen: size, at: CGPoint(x: x, y: y), reach: 18))
                    XCTAssertTrue(room.contains(p.frame))
                    XCTAssertGreaterThanOrEqual(p.bodyHeight, 44)
                    XCTAssertLessThanOrEqual(p.bodyHeight, 342)
                    XCTAssertTrue((28 ... p.frame.width - 28).contains(p.arrowX))
                    XCTAssertEqual(p.needsScroll, p.bodyHeight < 342)
                }
            }
        }
        XCTAssertNil(LightingSettingsPlacement(screen: CGSize(width: 100, height: 170), at: .zero, reach: 0))
        XCTAssertNil(LightingSettingsPlacement(screen: CGSize(width: 400, height: 155), at: .zero, reach: 0))
        XCTAssertNil(LightingSettingsPlacement(screen: screen, at: CGPoint(x: CGFloat.infinity, y: 0), reach: 0))
    }
}
