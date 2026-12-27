import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasSignatureCustodyTests: XCTestCase {
    func testUntouchedMissingOrUnreadableSignatureIsNotAnExplicitClear() {
        var unavailable = CanvasSignatureDraft([])
        XCTAssertNil(unavailable.edit())
        unavailable.clear()
        XCTAssertEqual(unavailable.edit(), [])

        let saved: [[CGPoint]] = [[CGPoint(x: 0.2, y: 0.3), CGPoint(x: 0.5, y: 0.7)]]
        var draft = CanvasSignatureDraft(saved)
        XCTAssertEqual(draft.strokes, saved)
        XCTAssertNil(draft.edit())
        guard let lead = draft.begin(CGPoint(x: 0.1, y: 0.4)) else {
            return XCTFail("fresh stroke not admitted")
        }
        XCTAssertTrue(draft.append(lead, CGPoint(x: 0.8, y: 0.9)))
        let detached = draft.edit()
        XCTAssertEqual(detached, [[0.2, 0.3, 0.5, 0.7], [0.1, 0.4, 0.8, 0.9]])
        draft.clear()
        XCTAssertEqual(draft.edit(), [])
        XCTAssertFalse(draft.append(lead, .zero))
        XCTAssertEqual(draft.edit(), [])
        XCTAssertEqual(detached?.count, 2)
        guard let fresh = draft.begin(.zero) else {
            return XCTFail("fresh stroke after Clear not admitted")
        }
        XCTAssertTrue(draft.append(fresh, CGPoint(x: 1, y: 1)))
        XCTAssertEqual(draft.edit(), [[0, 0, 1, 1]])
    }

    func testClosedReopenedOrDifferentCanvasCannotApproveAnOldVisit() {
        let session = NSObject()
        let other = NSObject()
        let visit = UUID()
        let owner = CanvasInfoOwner(session: session, folder: "/gallery/first", visit: visit)
        XCTAssertTrue(owner.matches(session: session, folder: "/gallery/first", visit: visit, open: true))
        XCTAssertFalse(owner.matches(session: session, folder: "/gallery/first", visit: visit, open: false))
        XCTAssertFalse(owner.matches(session: other, folder: "/gallery/first", visit: visit, open: true))
        XCTAssertFalse(owner.matches(session: session, folder: "/gallery/second", visit: visit, open: true))
        XCTAssertFalse(owner.matches(session: session, folder: "/gallery/first", visit: UUID(), open: true))
    }
}
