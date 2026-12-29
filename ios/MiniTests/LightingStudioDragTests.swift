import Foundation
import XCTest
@testable import MenrvaMini

final class LightingStudioDragTests: XCTestCase {
    func testFineAndReleaseOnlyTranslationsSendTheSameWholeDisplacement() {
        var fine = LightingStudioDrag(slop: 8)
        XCTAssertNil(fine.advance(CGSize(width: 3, height: 1)))
        XCTAssertNil(fine.advance(CGSize(width: 6, height: 2)))
        XCTAssertTrue(fine.tap, "Manhattan slop exactly eight is still a tap")
        XCTAssertEqual(fine.advance(CGSize(width: 9, height: 3)), CGSize(width: 9, height: 3))
        XCTAssertFalse(fine.tap)
        // The live owner uses advance on its ended translation too.
        XCTAssertEqual(fine.advance(CGSize(width: 12, height: 4)), CGSize(width: 3, height: 1))
        XCTAssertNil(fine.advance(CGSize(width: 12, height: 4)), "the ended location must never be replayed twice")

        var coarse = LightingStudioDrag(slop: 8)
        XCTAssertEqual(coarse.advance(CGSize(width: 12, height: 4)), CGSize(width: 12, height: 4))
        XCTAssertFalse(coarse.tap)
    }

    func testThePathRatherThanOnlyTheEndpointDeterminesWhetherItWasATap() {
        var loop = LightingStudioDrag(slop: 8)
        XCTAssertNil(loop.advance(CGSize(width: 5, height: 0)))
        XCTAssertNil(loop.advance(.zero), "a returned excursion owes zero movement")
        XCTAssertFalse(loop.tap, "the excursion exceeded path slop")
        XCTAssertEqual(loop.advance(CGSize(width: 1, height: 0)), CGSize(width: 1, height: 0))

        var click = LightingStudioDrag(slop: 8)
        XCTAssertNil(click.advance(CGSize(width: 6, height: 2)))
        XCTAssertTrue(click.tap)
    }

    func testPinchBeforeOrDuringDragSuppressesMovementAndTapUntilANewGesture() {
        var afterPinch = LightingStudioDrag(slop: 8, suppressed: true)
        XCTAssertNil(afterPinch.advance(CGSize(width: 30, height: 5)))
        XCTAssertFalse(afterPinch.tap)

        var oneFinger = LightingStudioDrag(slop: 8)
        XCTAssertNil(oneFinger.advance(CGSize(width: 3, height: 1)))
        oneFinger.suppress()
        XCTAssertNil(oneFinger.advance(CGSize(width: 20, height: 4)))
        XCTAssertFalse(oneFinger.tap)
        var moved = LightingStudioDrag(slop: 8)
        XCTAssertEqual(moved.advance(CGSize(width: 12, height: 4)), CGSize(width: 12, height: 4))
        moved.suppress()
        XCTAssertNil(moved.advance(CGSize(width: 30, height: 5)))
        XCTAssertFalse(moved.tap)

        var newGesture = LightingStudioDrag(slop: 8)
        XCTAssertTrue(newGesture.tap)
        XCTAssertEqual(newGesture.advance(CGSize(width: 12, height: 4)), CGSize(width: 12, height: 4))
    }
}
