import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasRecoveryWatchOwnerTests: XCTestCase {
    private func reading(
        reopened: UInt64 = 0, save: String? = nil, failure: String? = nil, material: MaterialRecoveryNotice? = nil
    ) -> CanvasRecoveryWatchOwner.Reading {
        CanvasRecoveryWatchOwner.Reading(reopened: reopened, saveFailure: save, failure: failure, material: material)
    }

    func testRepeatedTicksAndReadinessWakeShareOneQuietNativeReadSlot() throws {
        let session = CanvasSession(width: 64, height: 48)
        let owner = CanvasRecoveryWatchOwner()
        let watch = owner.begin(session: session)
        let native = try XCTUnwrap(owner.take(watch, session: session))
        XCTAssertNil(owner.take(watch, session: session))
        XCTAssertNil(owner.take(watch, session: session))
        XCTAssertNil(owner.take(watch, session: session))

        // The same production helper consumes a real, newly made native session's notices.
        let result = CanvasRecoveryWatchOwner.Reading.read(session)
        XCTAssertEqual(result.reopened, 0)
        XCTAssertNil(result.saveFailure)
        XCTAssertNil(result.failure)
        XCTAssertNil(result.material)
        // Native calls have returned, but their callback has not retired the occupied slot.
        XCTAssertNil(owner.take(watch, session: session))
        let quiet = try XCTUnwrap(owner.finish(
            native, session: session, reading: result, currentRecovery: { session.reopenedAfterLoss() }
        ))
        XCTAssertNil(quiet.reopened)
        XCTAssertNil(quiet.reading.saveFailure)
        XCTAssertNil(quiet.reading.failure)
        XCTAssertNil(quiet.reading.material)

        let next = try XCTUnwrap(owner.take(watch, session: session))
        XCTAssertNil(owner.finish(native, session: session, reading: result, currentRecovery: {
            XCTFail("a duplicate receipt must not read the current session")
            return 0
        }))
        XCTAssertNil(owner.take(watch, session: session))
        XCTAssertNotNil(owner.finish(next, session: session, reading: result, currentRecovery: { 0 }))
    }

    func testRecoveryRefreshIsMonotonicButUnchangedAndLowerReceiptsRetainDistinctWarnings() throws {
        let session = CanvasSession(width: 64, height: 48)
        let owner = CanvasRecoveryWatchOwner()
        let watch = owner.begin(session: session)
        let first = try XCTUnwrap(owner.take(watch, session: session))
        let advanced = try XCTUnwrap(owner.finish(first, session: session, reading: reading(reopened: 2), currentRecovery: { 3 }))
        XCTAssertEqual(advanced.reopened, 3, "native recovery advanced while this worker's result waited for Main")

        let material = MaterialRecoveryNotice(unavailableLayers: 2, historyRefused: true)
        let second = try XCTUnwrap(owner.take(watch, session: session))
        let warnings = try XCTUnwrap(owner.finish(
            second, session: session,
            reading: reading(reopened: 1, save: "storage", failure: "graphics or plugin", material: material),
            currentRecovery: { 2 }
        ))
        XCTAssertNil(warnings.reopened, "an older counter cannot replace the admitted recovery count")
        XCTAssertEqual(warnings.reading.saveFailure, "storage")
        XCTAssertEqual(warnings.reading.failure, "graphics or plugin")
        XCTAssertEqual(warnings.reading.material?.unavailableLayers, 2)
        XCTAssertEqual(warnings.reading.material?.historyRefused, true)

        let same = try XCTUnwrap(owner.take(watch, session: session))
        let still = try XCTUnwrap(owner.finish(
            same, session: session, reading: reading(reopened: 3, failure: "new independent failure"), currentRecovery: { 3 }
        ))
        XCTAssertNil(still.reopened)
        XCTAssertEqual(still.reading.failure, "new independent failure")
        let newest = try XCTUnwrap(owner.take(watch, session: session))
        XCTAssertEqual(owner.finish(newest, session: session, reading: reading(reopened: 4), currentRecovery: { 4 })?.reopened, 4)
    }

    func testStoppedOrReplacedWatchCannotPublishNorReleaseTheNewRead() throws {
        let session = CanvasSession(width: 64, height: 48)
        let owner = CanvasRecoveryWatchOwner()
        let first = owner.begin(session: session)
        let previous = try XCTUnwrap(owner.take(first, session: session))
        owner.revoke()
        XCTAssertFalse(owner.owns(first, session: session))
        XCTAssertNil(owner.take(first, session: session))

        let second = owner.begin(session: session)
        XCTAssertFalse(first === second)
        XCTAssertNil(owner.take(second, session: session), "old native work still actually holds the slot")
        let stale = reading(reopened: 99, save: "old storage", failure: "old plugin")
        XCTAssertNil(owner.finish(previous, session: session, reading: stale, currentRecovery: {
            XCTFail("a retired watch must not query the live recovery")
            return 99
        }))

        let current = try XCTUnwrap(owner.take(second, session: session))
        XCTAssertNil(owner.finish(previous, session: session, reading: stale, currentRecovery: {
            XCTFail("an old callback cannot retire the new slot")
            return 99
        }))
        XCTAssertNil(owner.take(second, session: session))
        XCTAssertEqual(owner.finish(current, session: session, reading: reading(reopened: 4), currentRecovery: { 4 })?.reopened, 4)

        // A fresh watch of the same exact session preserves its monotonic recovery receipt.
        let third = owner.begin(session: session)
        let returned = try XCTUnwrap(owner.take(third, session: session))
        let equal = try XCTUnwrap(owner.finish(returned, session: session, reading: reading(reopened: 4, failure: "new"), currentRecovery: { 4 }))
        XCTAssertNil(equal.reopened)
        XCTAssertEqual(equal.reading.failure, "new")

        let stopped = try XCTUnwrap(owner.take(third, session: session))
        owner.revoke()
        XCTAssertNil(owner.finish(stopped, session: session, reading: stale, currentRecovery: {
            XCTFail("a stopped canvas must not refresh or query recovery")
            return 99
        }))
        XCTAssertNil(owner.take(third, session: session))
    }

    func testAnotherNativeSessionHasItsOwnRecoveryCountAndRejectsForeignCallbacks() throws {
        let session = CanvasSession(width: 64, height: 48)
        let other = CanvasSession(width: 64, height: 48)
        let owner = CanvasRecoveryWatchOwner()
        let first = owner.begin(session: session)
        XCTAssertFalse(owner.owns(first, session: other))
        XCTAssertNil(owner.take(first, session: other))
        let read = try XCTUnwrap(owner.take(first, session: session))
        XCTAssertEqual(owner.finish(read, session: session, reading: reading(reopened: 8), currentRecovery: { 8 })?.reopened, 8)

        let leaving = try XCTUnwrap(owner.take(first, session: session))
        let second = owner.begin(session: other)
        XCTAssertNil(owner.take(second, session: other))
        XCTAssertNil(owner.finish(leaving, session: other, reading: reading(reopened: 9, failure: "old artwork"), currentRecovery: {
            XCTFail("must not query another session on the retired completion")
            return 9
        }))
        let current = try XCTUnwrap(owner.take(second, session: other))
        XCTAssertEqual(owner.finish(current, session: other, reading: reading(reopened: 1), currentRecovery: { 1 })?.reopened, 1)
    }

    func testTimerWatchTokenDoesNotRetainTheSessionItIdentifies() throws {
        let owner = CanvasRecoveryWatchOwner()
        weak var released: NSObject?
        var retainedWatch: CanvasRecoveryWatchOwner.Watch?
        autoreleasepool {
            let identity = NSObject()
            released = identity
            retainedWatch = owner.begin(session: identity)
        }
        XCTAssertNil(released)
        XCTAssertNotNil(retainedWatch)
    }
}
