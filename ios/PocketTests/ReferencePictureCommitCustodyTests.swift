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
