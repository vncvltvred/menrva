import SwiftUI
import XCTest
@testable import MenrvaMini

final class PocketPanelTouchGateTests: XCTestCase {
    func testActualFourOrdinaryPanelsOnly() {
        for panel in [Panel.brushes, .layers, .color, .actions] {
            XCTAssertTrue(panel.pocketConsumesCanvasTouch)
        }
        XCTAssertFalse(Panel.none.pocketConsumesCanvasTouch)
        XCTAssertFalse(Panel.adjustments.pocketConsumesCanvasTouch)
    }

    func testDismissedGestureRetainsAllPhysicalTouchesUntilTheirLiftsOrCancellation() {
        var gate = PocketPanelTouchGate<Int>()
        XCTAssertFalse(gate.begin([1], dismiss: false))
        XCTAssertFalse(gate.swallowing)
        XCTAssertTrue(gate.begin([2], dismiss: true))
        XCTAssertTrue(gate.swallowing)
        // The panel is already closed. A second simultaneous finger must not
        // become a new brush stroke or pinch in the same physical gesture.
        XCTAssertTrue(gate.begin([3], dismiss: false))
        XCTAssertTrue(gate.finish([2]))
        XCTAssertTrue(gate.swallowing)
        XCTAssertTrue(gate.finish([999])) // unrelated end cannot clear the latch
        XCTAssertTrue(gate.swallowing)
        XCTAssertTrue(gate.finish([3]))
        XCTAssertFalse(gate.swallowing)
        XCTAssertFalse(gate.begin([4], dismiss: false))
        XCTAssertTrue(gate.begin([5, 6], dismiss: true))
        gate.reset() // view detached
        XCTAssertFalse(gate.swallowing)
        XCTAssertFalse(gate.finish([5, 6]))
    }

    func testReplacementFingerInOneUIKitEventIsSwallowedInBothCallbackOrders() {
        // These are the same view-scoped live-touch snapshots CanvasView extracts
        // from UIEvent.touches(for: self). An ended/cancelled key is not live.
        for endingFirst in [true, false] {
            var gate = PocketPanelTouchGate<Int>()
            XCTAssertTrue(gate.begin([10], dismiss: true, live: [10]))
            if endingFirst {
                XCTAssertTrue(gate.finish([10], live: [11]))
                XCTAssertEqual(gate.held, [11])
                XCTAssertTrue(gate.begin([11], dismiss: false, live: [11]))
            } else {
                XCTAssertTrue(gate.begin([11], dismiss: false, live: [11]))
                XCTAssertTrue(gate.finish([10], live: [11]))
            }
            XCTAssertEqual(gate.held, [11])
            // Replacement is never admitted to core, including a move/second replacement.
            XCTAssertTrue(gate.begin([11], dismiss: false, live: [11]))
            XCTAssertTrue(gate.finish([11], live: [12]))
            XCTAssertTrue(gate.begin([12], dismiss: false, live: [12]))
            XCTAssertEqual(gate.held, [12])
            XCTAssertTrue(gate.finish([12], live: []))
            XCTAssertFalse(gate.swallowing)
            // A separately begun, fresh physical gesture MUST still paint.
            XCTAssertFalse(gate.begin([13], dismiss: false, live: [13]))
            XCTAssertFalse(gate.finish([13], live: []))
        }
    }

    func testCancelledFingerWithLiveReplacementAndInterruptionReleaseOwnership() {
        var gate = PocketPanelTouchGate<Int>()
        XCTAssertTrue(gate.begin([20, 21], dismiss: true, live: [20, 21]))
        // touchesCancelled and touchesEnded use exactly the same finish owner. A cancellation
        // subset must keep both the still-down finger and the joining finger in that event.
        XCTAssertTrue(gate.finish([20], live: [21, 22]))
        XCTAssertEqual(gate.held, [21, 22])
        XCTAssertTrue(gate.finish([21, 22], live: []))
        XCTAssertFalse(gate.swallowing)
        XCTAssertFalse(gate.begin([23], dismiss: false, live: [23]))

        XCTAssertTrue(gate.begin([30], dismiss: true, live: [30, 31]))
        XCTAssertEqual(gate.held, [30, 31])
        // willResignActive or detach, before UIKit's terminal callback: clear only this latch.
        gate.reset()
        XCTAssertFalse(gate.swallowing)
        XCTAssertFalse(gate.finish([30, 31], live: []))
        XCTAssertFalse(gate.begin([32], dismiss: false, live: [32]))
        XCTAssertFalse(gate.finish([32], live: []))
    }

    func testLandscapeAndDismissalLaneUsePhysicalPointsAtPluginScale() {
        for scale in [CGFloat(0.5), 1.0, 1.25] {
            let portrait = PocketControlMetrics(screen: CGSize(width: 390 / scale, height: 844 / scale),
                                               insets: EdgeInsets(top: 47 / scale, leading: 0, bottom: 34 / scale, trailing: 0), scale: scale)
            XCTAssertFalse(portrait.compact)
            XCTAssertGreaterThanOrEqual(portrait.target * scale, 44)
            let place = portrait.panel(dockShown: true)
            let outside = portrait.screen.height - place.bottom - place.height - portrait.insets.top - portrait.top
            XCTAssertGreaterThanOrEqual(outside * scale, 44, "reachable canvas dismissal strip")
            let landscape = PocketControlMetrics(screen: CGSize(width: 780 / scale, height: 390 / scale),
                                                 insets: EdgeInsets(top: 0, leading: 44 / scale, bottom: 21 / scale, trailing: 44 / scale), scale: scale)
            XCTAssertTrue(landscape.compact)
            XCTAssertGreaterThanOrEqual(landscape.target * scale, 44)
        }
    }
}
