import Foundation
import XCTest
@testable import MenrvaMini

final class MaterialThumbnailOwnerTests: XCTestCase {
    func testOldMaterialTileCannotPublishOnAnotherPartOrReturnToTheSamePart() {
        let owner = MaterialThumbnailOwner()
        let session = NSObject()
        var part = 0
        let layer: UInt64 = 1
        var shown: [Int: String] = [:]
        func publish(_ request: MaterialThumbnailOwner.Request, channel: Int, pixels: String) -> Bool {
            guard owner.accepts(request, session: session, part: part, layer: layer) else { return false }
            shown[channel] = pixels
            return true
        }

        let first = owner.begin(session: session, part: part, layer: layer)
        XCTAssertTrue(publish(first, channel: 0, pixels: "A color"))
        owner.revoke()
        shown.removeAll()
        part = 1
        let second = owner.begin(session: session, part: part, layer: layer)
        XCTAssertFalse(publish(first, channel: 1, pixels: "A roughness"))
        XCTAssertTrue(publish(second, channel: 1, pixels: "B roughness"))
        owner.revoke()
        shown.removeAll()
        part = 0
        let returned = owner.begin(session: session, part: part, layer: layer)
        XCTAssertFalse(publish(first, channel: 1, pixels: "A retired"))
        XCTAssertFalse(publish(second, channel: 1, pixels: "B retired"))
        XCTAssertTrue(publish(returned, channel: 1, pixels: "A current"))
        XCTAssertEqual(shown, [1: "A current"])
    }

    func testNewestReadWinsAndClosedOrRecoveredTrayCannotAcceptTheOldRead() {
        let owner = MaterialThumbnailOwner()
        let session = NSObject()
        let first = owner.begin(session: session, part: 0, layer: 1)
        let latest = owner.begin(session: session, part: 0, layer: 1)
        XCTAssertFalse(owner.accepts(first, session: session, part: 0, layer: 1))
        XCTAssertTrue(owner.accepts(latest, session: session, part: 0, layer: 1))
        XCTAssertFalse(owner.accepts(latest, session: session, part: 0, layer: 2))
        XCTAssertFalse(owner.accepts(latest, session: session, part: 0, layer: nil))
        XCTAssertFalse(owner.accepts(latest, session: NSObject(), part: 0, layer: 1))
        owner.revoke()
        XCTAssertFalse(owner.accepts(latest, session: session, part: 0, layer: 1))
        let recovered = owner.begin(session: session, part: 0, layer: 1)
        XCTAssertTrue(owner.accepts(recovered, session: session, part: 0, layer: 1))
        XCTAssertFalse(owner.accepts(latest, session: session, part: 0, layer: 1))
    }
}
