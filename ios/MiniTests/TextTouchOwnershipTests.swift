import CoreGraphics
import XCTest
@testable import MenrvaMini

final class TextTouchOwnershipTests: XCTestCase {
    func testSecondFingerBeforeEditingStartsNavigationButNeverRetargetsManipulation() {
        let pending = TextContactOwner.tentative
        XCTAssertEqual(pending.next(secondFinger: true, pastSlop: true), .navigation)
        let dragging = pending.next(secondFinger: false, pastSlop: true)
        XCTAssertEqual(dragging, .manipulation)
        let frozen = dragging.next(secondFinger: true, pastSlop: true)
        XCTAssertEqual(frozen, .frozen)
        XCTAssertEqual(frozen.next(secondFinger: false, pastSlop: true), .frozen)
        XCTAssertEqual(TextContactOwner.navigation.next(secondFinger: false, pastSlop: true), .navigation)
    }

    func testPanAndPinchAreCenteredOnPreviousContactPositions() throws {
        let pan = try XCTUnwrap(TextViewportStep.between([CGPoint(x: 10, y: 20)], [CGPoint(x: 15, y: 29)]))
        XCTAssertEqual(pan.pivot, CGPoint(x: 10, y: 20))
        XCTAssertEqual(pan.pan, CGPoint(x: 5, y: 9))
        XCTAssertEqual(pan.zoom, 1)
        let pinch = try XCTUnwrap(TextViewportStep.between(
            [CGPoint(x: 10, y: 20), CGPoint(x: 30, y: 20)],
            [CGPoint(x: 5, y: 24), CGPoint(x: 45, y: 24)]
        ))
        XCTAssertEqual(pinch.pivot, CGPoint(x: 20, y: 20))
        XCTAssertEqual(pinch.pan, CGPoint(x: 5, y: 4))
        XCTAssertEqual(pinch.zoom, 2)
    }

    func testPointerChangesAndInvalidGeometryCannotJumpTheViewport() {
        XCTAssertNil(TextViewportStep.between([.zero], [.zero, CGPoint(x: 5, y: 6)]))
        XCTAssertNil(TextViewportStep.between([CGPoint(x: .nan, y: 0)], [.zero]))
        XCTAssertNil(TextViewportStep.between([.zero, CGPoint(x: 10, y: 0)], [.zero, .zero]))
        XCTAssertEqual(TextViewportStep.between([.zero, .zero], [.zero, CGPoint(x: 10, y: 0)])?.zoom, 1)
    }
}
