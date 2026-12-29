import Foundation
import XCTest
@testable import MenrvaMini

final class ActiveModelThumbnailOwnerTests: XCTestCase {
    func testPartAndChannelVisitsDoNotReviveAnOldLayerRead() throws {
        let owner = ActiveModelThumbnailOwner()
        let session = NSObject()
        let id: UInt64 = 1
        var part = 0
        var channel = 0
        var shown: [UInt64: String] = [:]
        func currentRead() throws -> ActiveModelThumbnailOwner.Request {
            let batch = owner.batch(session: session, part: part, channel: channel)
            return try XCTUnwrap(owner.read(batch, layer: id))
        }
        func publish(_ request: ActiveModelThumbnailOwner.Request, pixels: String) -> Bool {
            guard owner.accepts(request, session: session, part: part, channel: channel) else { return false }
            shown[request.layer] = pixels
            return true
        }

        let a = try currentRead()
        XCTAssertTrue(publish(a, pixels: "A color"))
        owner.revoke()
        shown.removeAll()
        part = 1
        let b = try currentRead()
        XCTAssertFalse(publish(a, pixels: "A retired"))
        XCTAssertTrue(publish(b, pixels: "B color"))
        owner.revoke()
        shown.removeAll()
        channel = 1
        let rough = try currentRead()
        XCTAssertFalse(publish(b, pixels: "B retired"))
        XCTAssertTrue(publish(rough, pixels: "B roughness"))
        owner.revoke()
        shown.removeAll()
        part = 0
        channel = 0
        let returned = try currentRead()
        XCTAssertFalse(publish(a, pixels: "A old"))
        XCTAssertFalse(publish(b, pixels: "B old"))
        XCTAssertFalse(publish(rough, pixels: "B rough old"))
        XCTAssertTrue(publish(returned, pixels: "A current"))
        XCTAssertEqual(shown, [id: "A current"])
    }

    func testNewBatchDoesNotDisplaceUnrelatedReadAndRetiredRowCannotPublish() throws {
        let owner = ActiveModelThumbnailOwner()
        let session = NSObject()
        let first = owner.batch(session: session, part: 0, channel: 0)
        let a = try XCTUnwrap(owner.read(first, layer: 1))
        let b = try XCTUnwrap(owner.read(first, layer: 2))
        let next = owner.batch(session: session, part: 0, channel: 0)
        XCTAssertFalse(owner.accepts(first, session: session, part: 0, channel: 0))
        XCTAssertNil(owner.read(first, layer: 1))
        XCTAssertTrue(owner.accepts(a, session: session, part: 0, channel: 0))
        let newB = try XCTUnwrap(owner.read(next, layer: 2))
        XCTAssertFalse(owner.accepts(b, session: session, part: 0, channel: 0))
        XCTAssertTrue(owner.accepts(a, session: session, part: 0, channel: 0))
        XCTAssertTrue(owner.accepts(newB, session: session, part: 0, channel: 0))
        XCTAssertNil(owner.read(next, layer: 2))
        owner.retain([2])
        XCTAssertFalse(owner.accepts(a, session: session, part: 0, channel: 0))
        XCTAssertTrue(owner.accepts(newB, session: session, part: 0, channel: 0))
        owner.revoke()
        XCTAssertFalse(owner.accepts(newB, session: session, part: 0, channel: 0))
        let after = owner.batch(session: session, part: 0, channel: 0)
        let recovered = try XCTUnwrap(owner.read(after, layer: 2))
        XCTAssertTrue(owner.accepts(recovered, session: session, part: 0, channel: 0))
        XCTAssertFalse(owner.accepts(recovered, session: NSObject(), part: 0, channel: 0))
    }
}
