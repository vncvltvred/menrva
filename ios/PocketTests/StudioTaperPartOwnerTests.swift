import Foundation
import XCTest
@testable import MenrvaMini

final class StudioTaperPartOwnerTests: XCTestCase {
    func testHeldLinkedTaperDoesNotWriteTheOtherPartOrReviveWhenReturning() {
        let owner = StudioTaperPartOwner()
        var second = false
        var starts: [Float] = [0.2, 0.3]
        var ends: [Float] = [0.2, 0.7]
        var writes: [String] = []
        func move(_ held: UUID, start: Bool, value: Float) -> Bool {
            owner.move(held: held, start: start, linked: !second, value: value) { first, value in
                let part = second ? 1 : 0
                writes.append("\(part):\(first ? "start" : "end")")
                if first {
                    starts[part] = value
                } else {
                    ends[part] = value
                }
            }
        }
        func select(_ requested: Bool) {
            guard second != requested else { return }
            owner.revoke()
            second = requested
        }

        let primary = owner.receipt
        XCTAssertTrue(move(primary, start: false, value: 0.4))
        XCTAssertEqual(writes, ["0:end", "0:start"])
        XCTAssertEqual(starts, [0.4, 0.3])
        XCTAssertEqual(ends, [0.4, 0.7])
        writes.removeAll()
        select(false)
        XCTAssertEqual(owner.receipt, primary)

        select(true)
        let secondary = owner.receipt
        XCTAssertFalse(move(primary, start: true, value: 0.8))
        XCTAssertTrue(writes.isEmpty)
        XCTAssertTrue(move(secondary, start: false, value: 0.5))
        XCTAssertEqual(writes, ["1:end"])
        XCTAssertEqual(starts, [0.4, 0.3])
        XCTAssertEqual(ends, [0.4, 0.5])
        writes.removeAll()

        select(false)
        XCTAssertFalse(move(primary, start: true, value: 0.9))
        XCTAssertFalse(move(secondary, start: true, value: 0.9))
        XCTAssertTrue(writes.isEmpty)
        XCTAssertEqual(starts, [0.4, 0.3])
        XCTAssertEqual(ends, [0.4, 0.5])
        let fresh = owner.receipt
        XCTAssertTrue(move(fresh, start: true, value: 0.6))
        XCTAssertEqual(writes, ["0:start", "0:end"])
        owner.revoke() // close or another visit
        XCTAssertFalse(move(fresh, start: false, value: 0.1))
        XCTAssertEqual(starts, [0.6, 0.3])
        XCTAssertEqual(ends, [0.6, 0.5])
    }

    func testCurveGestureAndDeferredNodeMenuCannotCrossPartEpochOrChangedPoints() {
        let owner = StudioTaperPartOwner()
        let original: [CGPoint] = [.zero, CGPoint(x: 0.5, y: 0.4), CGPoint(x: 1, y: 1)]
        let secondary: [CGPoint] = [CGPoint(x: 0, y: 0.1), CGPoint(x: 0.4, y: 0.7), CGPoint(x: 1, y: 0.9)]
        let moved: [CGPoint] = [.zero, CGPoint(x: 0.6, y: 0.3), CGPoint(x: 1, y: 1)]
        let linear: [CGPoint] = [.zero, CGPoint(x: 1, y: 1)]
        var primary = original
        var other = secondary
        var second = false
        var writes = 0

        func move(_ receipt: UUID, _ next: [CGPoint]) -> Bool {
            owner.moveCurve(held: receipt, before: second ? other : primary, after: next) {
                if second {
                    other = $0
                } else {
                    primary = $0
                }
                writes += 1
            }
        }

        func menu(_ receipt: UUID, _ shown: [CGPoint]) -> NodeMenuAsk {
            NodeMenuAsk(points: shown, index: 1, box: .zero, admitted: {
                owner.current(receipt) && (second ? other : primary) == shown
            }) { next in
                _ = move(receipt, next)
            }
        }

        let held = owner.receipt
        let oldMenu = menu(held, original)
        XCTAssertTrue(move(held, moved))
        XCTAssertFalse(oldMenu.apply(linear))
        XCTAssertFalse(move(held, moved))
        let currentMenu = menu(held, moved)
        owner.revoke()
        second = true
        XCTAssertFalse(move(held, linear))
        XCTAssertFalse(currentMenu.apply(linear))
        XCTAssertEqual(other, secondary)
        owner.revoke()
        second = false
        XCTAssertFalse(move(held, linear))
        XCTAssertFalse(currentMenu.apply(linear))
        XCTAssertEqual(primary, moved)
        XCTAssertEqual(writes, 1)
        let freshMenu = menu(owner.receipt, moved)
        XCTAssertTrue(freshMenu.apply(linear))
        XCTAssertEqual(primary, linear)
        XCTAssertEqual(other, secondary)
        XCTAssertEqual(writes, 2)
    }

    func testGenericNodeMenuRetainsItsDefaultIndependentAdmission() {
        let points: [CGPoint] = [.zero, CGPoint(x: 0.5, y: 0.4), CGPoint(x: 1, y: 1)]
        let linear: [CGPoint] = [.zero, CGPoint(x: 1, y: 1)]
        var received: [CGPoint] = []
        let menu = NodeMenuAsk(points: points, index: 1, box: .zero) { received = $0 }
        XCTAssertTrue(menu.apply(linear))
        XCTAssertEqual(received, linear)
    }

    func testLinkedSecondWriteCannotCrossARevokedReceipt() {
        let owner = StudioTaperPartOwner()
        let held = owner.receipt
        var writes: [Bool] = []
        XCTAssertTrue(owner.move(held: held, start: false, linked: true, value: 0.5) { start, _ in
            writes.append(start)
            owner.revoke()
        })
        XCTAssertEqual(writes, [false])
        XCTAssertFalse(owner.move(held: held, start: true, linked: true, value: 0.5) { start, _ in
            writes.append(start)
        })
        XCTAssertEqual(writes, [false])
    }
}
