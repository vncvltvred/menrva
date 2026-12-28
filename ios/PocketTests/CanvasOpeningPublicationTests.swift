import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasOpeningPublicationTests: XCTestCase {
    func testNativeReadAndBrushPreparationCannotConsumeRetiredTicketsOrClearNewerOpen() throws {
        let visitA = UUID(), visitB = UUID()
        let listingA = UUID(), listingB = UUID()
        let routeA = GalleryOpeningRoute(visit: visitA, listing: listingA)
        let routeB = GalleryOpeningRoute(visit: visitB, listing: listingB)
        var reader = CanvasOpeningOwner()
        var brushes = CanvasOpeningOwner()
        let firstRead = try XCTUnwrap(reader.begin(route: routeA))
        reader.retire(visit: visitA)
        let secondRead = try XCTUnwrap(reader.begin(route: routeB))
        XCTAssertFalse(reader.consume(firstRead))
        XCTAssertEqual(reader.current, secondRead)
        XCTAssertTrue(reader.consume(secondRead))

        let firstBrush = try XCTUnwrap(brushes.begin(route: routeA))
        brushes.retire(visit: visitA) // actual stack navigation retires the old preparation
        let secondBrush = try XCTUnwrap(brushes.begin(route: routeB))
        XCTAssertFalse(brushes.consume(firstBrush)) // delayed real brush callback's ticket
        XCTAssertEqual(brushes.current, secondBrush)
        XCTAssertTrue(brushes.consume(secondBrush))
        XCTAssertFalse(brushes.consume(secondBrush))

        let fresh = try XCTUnwrap(brushes.begin(route: routeB))
        brushes.retire(listing: listingA)
        XCTAssertEqual(brushes.current, fresh)
        brushes.retire(listing: listingB)
        XCTAssertFalse(brushes.consume(fresh))

        let recent = try XCTUnwrap(brushes.begin(route: GalleryOpeningRoute(visit: visitB, listing: nil)))
        brushes.retire(listing: listingB) // widget admission owns a visit, not the displayed rows
        XCTAssertEqual(brushes.current, recent)
        brushes.retire(visit: visitB)
        XCTAssertFalse(brushes.consume(recent))
        let unsaved = try XCTUnwrap(brushes.begin(route: nil))
        brushes.retire(listing: listingA)
        brushes.retire(visit: visitA)
        XCTAssertTrue(brushes.consume(unsaved))
    }

    func testActualNativeReviewedSourceMustRemainCurrentAtFinalPublicationEvenAfterOpened() throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let root = base.appendingPathComponent("gallery")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: base) }
        let store = ArtworkStore.openKeepingEmptyStacks(root: root.path)
        let path = store.newFolder(folder: nil)
        do {
            let session = CanvasSession(width: 16, height: 12)
            try session.save(dir: path)
        }
        let shown = try XCTUnwrap(store.list(folder: nil).compactMap { entry -> GalleryArtwork? in
            if case let .artwork(artwork) = entry { return artwork }
            return nil
        }.first)
        let receipt = try XCTUnwrap(store.captureMobileOpen(shown: shown))
        let session = try store.openMobileReviewed(review: receipt)
        defer { session.releaseCanvas() }
        let visit = UUID(), listing = UUID()
        let origin = OpenArtworkOrigin.reviewed(review: receipt, route: GalleryOpeningRoute(visit: visit, listing: listing))
        XCTAssertTrue(origin.canPublish(visit: visit, listing: listing, store: store))
        XCTAssertFalse(origin.canPublish(visit: UUID(), listing: listing, store: store))
        XCTAssertFalse(origin.canPublish(visit: visit, listing: UUID(), store: store))

        // During the delayed brush stage the old native session and receipt
        // still exist, but the same path now contains a different document
        // directory with even identical metadata bytes.
        let dir = URL(fileURLWithPath: path)
        let marker = dir.appendingPathComponent("artwork.json")
        let bytes = try Data(contentsOf: marker)
        let retired = base.appendingPathComponent("retired")
        try FileManager.default.moveItem(at: dir, to: retired)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        try bytes.write(to: marker)
        XCTAssertFalse(origin.canPublish(visit: visit, listing: listing, store: store))
        XCTAssertFalse(origin.mayKeepAside)
        XCTAssertTrue(OpenArtworkOrigin.new.mayKeepAside)
        XCTAssertFalse(OpenArtworkOrigin.savedImport.mayKeepAside)
        XCTAssertEqual(try Data(contentsOf: marker), bytes)
        XCTAssertEqual(try Data(contentsOf: retired.appendingPathComponent("artwork.json")), bytes)
    }
}
