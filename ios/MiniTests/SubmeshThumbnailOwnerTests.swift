import Foundation
import XCTest
@testable import MenrvaMini

final class SubmeshThumbnailOwnerTests: XCTestCase {
    func testRepeatedRefreshKeepsOneSlotAndPublishesOnlyTheLatestCompleteBatch() throws {
        let session = CanvasSession(width: 64, height: 48)
        let rows = [
            SubmeshInfo(name: "Robe", textureSet: 0),
            SubmeshInfo(name: "Boot", textureSet: 1),
            SubmeshInfo(name: "Belt", textureSet: 1),
        ]
        let owner = SubmeshThumbnailOwner<String>()
        let visit = owner.beginVisit(session: session, rows: rows, recovery: session.reopenedAfterLoss())
        XCTAssertTrue(owner.offer(visit))
        let first = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertEqual(first.index, 0)
        XCTAssertNil(owner.finish(first, image: "old-0", visit: visit, session: session, recovery: 0))
        let blocked = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertEqual(blocked.index, 1)

        // Two newer refreshes arrive while an actual row slot is held. Neither can start
        // another read, and the partially collected old batch must never be published.
        XCTAssertTrue(owner.offer(visit))
        XCTAssertTrue(owner.offer(visit))
        XCTAssertNil(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertNil(owner.finish(blocked, image: "old-1", visit: visit, session: session, recovery: 0))

        let a = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertEqual(a.index, 0)
        XCTAssertNil(owner.finish(blocked, image: "stale duplicate", visit: visit, session: session, recovery: 0))
        XCTAssertNil(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertNil(owner.finish(a, image: "new-0", visit: visit, session: session, recovery: 0))
        let b = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertEqual(b.index, 1)
        // A missing native picture must not suppress the rest of the current batch.
        XCTAssertNil(owner.finish(b, image: nil, visit: visit, session: session, recovery: 0))
        let c = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertEqual(c.index, 2)
        XCTAssertEqual(owner.finish(c, image: "new-2", visit: visit, session: session, recovery: 0),
                       [0: "new-0", 2: "new-2"])
        XCTAssertNil(owner.take(visit: visit, session: session, recovery: 0))
    }

    func testRecoveryAndSameLookingNewCatalogCannotReleaseOrPublishAnotherVisitsRead() throws {
        let session = CanvasSession(width: 64, height: 48)
        let foreign = CanvasSession(width: 64, height: 48)
        let rows = [SubmeshInfo(name: "Same", textureSet: 0), SubmeshInfo(name: "Same", textureSet: 1)]
        let owner = SubmeshThumbnailOwner<String>()
        let firstVisit = owner.beginVisit(session: session, rows: rows, recovery: 0)
        XCTAssertTrue(owner.offer(firstVisit))
        XCTAssertNil(owner.take(visit: firstVisit, session: foreign, recovery: 0))
        XCTAssertNil(owner.take(visit: firstVisit, session: session, recovery: 1))
        let first = try XCTUnwrap(owner.take(visit: firstVisit, session: session, recovery: 0))
        // Same retained session, but the native recovery count changed during the read.
        XCTAssertNil(owner.finish(first, image: "pre-recovery", visit: firstVisit, session: session, recovery: 1))
        XCTAssertNil(owner.take(visit: firstVisit, session: session, recovery: 0))

        let secondVisit = owner.beginVisit(session: session, rows: rows, recovery: 1)
        XCTAssertTrue(owner.offer(secondVisit))
        let second = try XCTUnwrap(owner.take(visit: secondVisit, session: session, recovery: 1))
        let thirdVisit = owner.beginVisit(session: session, rows: rows, recovery: 1)
        XCTAssertEqual(thirdVisit.rows, secondVisit.rows)
        XCTAssertFalse(thirdVisit === secondVisit)
        XCTAssertFalse(owner.offer(secondVisit))
        XCTAssertTrue(owner.offer(thirdVisit))
        XCTAssertNil(owner.take(visit: thirdVisit, session: session, recovery: 1))
        XCTAssertNil(owner.finish(second, image: "old catalog", visit: thirdVisit, session: session, recovery: 1))

        let third = try XCTUnwrap(owner.take(visit: thirdVisit, session: session, recovery: 1))
        owner.revoke()
        let otherVisit = owner.beginVisit(session: foreign, rows: rows, recovery: 0)
        XCTAssertTrue(owner.offer(otherVisit))
        XCTAssertNil(owner.take(visit: otherVisit, session: foreign, recovery: 0))
        XCTAssertNil(owner.finish(third, image: "closed artwork", visit: otherVisit, session: foreign, recovery: 0))

        let a = try XCTUnwrap(owner.take(visit: otherVisit, session: foreign, recovery: 0))
        XCTAssertTrue(a.visit.session === foreign)
        XCTAssertNil(owner.finish(third, image: "old completion again", visit: otherVisit, session: foreign, recovery: 0))
        XCTAssertNil(owner.take(visit: otherVisit, session: foreign, recovery: 0))
        XCTAssertNil(owner.finish(a, image: "foreign-0", visit: otherVisit, session: foreign, recovery: 0))
        let b = try XCTUnwrap(owner.take(visit: otherVisit, session: foreign, recovery: 0))
        XCTAssertEqual(owner.finish(b, image: "foreign-1", visit: otherVisit, session: foreign, recovery: 0),
                       [0: "foreign-0", 1: "foreign-1"])
    }

    func testAbandonedReadWithoutLiveRouteCannotPublishOrRestart() throws {
        let session = CanvasSession(width: 64, height: 48)
        let owner = SubmeshThumbnailOwner<String>()
        let rows = [SubmeshInfo(name: "Body", textureSet: 0)]
        let visit = owner.beginVisit(session: session, rows: rows, recovery: 0)
        XCTAssertTrue(owner.offer(visit))
        let read = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertNil(owner.finish(read, image: "late", visit: nil, session: nil, recovery: nil))
        XCTAssertNil(owner.take(visit: visit, session: session, recovery: 0))

        // Staying on the same valid scene may request a fresh batch.
        XCTAssertTrue(owner.offer(visit))
        let fresh = try XCTUnwrap(owner.take(visit: visit, session: session, recovery: 0))
        XCTAssertEqual(owner.finish(fresh, image: "current", visit: visit, session: session, recovery: 0),
                       [0: "current"])
    }
}
