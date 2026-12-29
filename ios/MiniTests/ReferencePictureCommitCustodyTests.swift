import Foundation
import XCTest
@testable import MenrvaMini

final class ReferencePictureCommitCustodyTests: XCTestCase {
    func testPendingFailedOrCancelledRequestLeavesAcceptedRevisionUnchanged() {
        var custody = ReferencePictureCustody()
        let accepted = custody.revision
        let first = custody.begin()
        XCTAssertEqual(custody.revision, accepted)
        let second = custody.begin()
        XCTAssertFalse(custody.finish(first, accepted: true))
        XCTAssertTrue(custody.owns(second))
        XCTAssertTrue(custody.finish(second, accepted: false))
        XCTAssertEqual(custody.revision, accepted)
        let late = custody.begin()
        custody.cancel() // final/background save admission closes
        XCTAssertFalse(custody.finish(late, accepted: true))
        XCTAssertEqual(custody.revision, accepted)
        let reopened = custody.begin()
        XCTAssertFalse(custody.finish(late, accepted: true))
        XCTAssertTrue(custody.finish(reopened, accepted: true))
        XCTAssertNotEqual(custody.revision, accepted)
        XCTAssertFalse(custody.finish(reopened, accepted: true))
    }

    func testRestorationAcceptsRetainedPaneAfterReindexButRejectsRemovedOrReplacedOwner() {
        var custody = ReferencePictureCustody()
        let captured = custody.revision
        // Native receipt matching uses the surviving pane's current index, not its old one.
        XCTAssertTrue(custody.acceptsRestoration(captured, stillOwned: { true }))
        // A failed/cancelled selection has not replaced the accepted picture.
        let pending = custody.begin()
        XCTAssertTrue(custody.acceptsRestoration(captured, stillOwned: { true }))
        XCTAssertTrue(custody.finish(pending, accepted: false))
        XCTAssertTrue(custody.acceptsRestoration(captured, stillOwned: { true }))
        // A removed pane or a replaced native picture cannot admit that old receipt.
        XCTAssertFalse(custody.acceptsRestoration(captured, stillOwned: { false }))
        let newer = custody.begin()
        XCTAssertTrue(custody.finish(newer, accepted: true))
        XCTAssertFalse(custody.acceptsRestoration(captured, stillOwned: {
            XCTFail("A retired accepted revision should not even query its former native owner")
            return true
        }))
        let after = custody.revision
        XCTAssertTrue(custody.acceptsRestoration(after, stillOwned: { true }))
        custody.clear()
        XCTAssertFalse(custody.acceptsRestoration(after, stillOwned: { true }))
    }

    func testClearAndNewerAcceptedPictureRevokeRestorationAndLatePublication() {
        var custody = ReferencePictureCustody()
        let restoreRevision = custody.revision
        let pending = custody.begin()
        custody.clear()
        XCTAssertNotEqual(custody.revision, restoreRevision)
        XCTAssertFalse(custody.owns(pending))
        XCTAssertFalse(custody.finish(pending, accepted: true))
        let fresh = custody.begin()
        let afterClear = custody.revision
        XCTAssertTrue(custody.finish(fresh, accepted: true))
        XCTAssertNotEqual(custody.revision, afterClear)
    }
}
