import Foundation
import XCTest
@testable import MenrvaMini

final class GalleryDeletionOwnerTests: XCTestCase {
    func testCancelledAndRetiredGalleryQuestionsCannotConsumeAReplacement() throws {
        var owner = GalleryDeletionOwner()
        let hostA = UUID(), hostB = UUID()
        let listingA = UUID(), listingB = UUID()
        let first = try XCTUnwrap(owner.begin(listing: listingA, host: hostA))
        XCTAssertFalse(owner.retire(host: hostB))
        XCTAssertTrue(owner.retire(host: hostA))
        let second = try XCTUnwrap(owner.begin(listing: listingB, host: hostB))
        XCTAssertFalse(owner.accept(first, listing: listingA, reviewed: true))
        XCTAssertEqual(owner.pending, second)
        XCTAssertTrue(owner.accept(second, listing: listingB, reviewed: true))
        XCTAssertFalse(owner.cancel(first))
        XCTAssertTrue(owner.consume(second, listing: listingB))
        XCTAssertFalse(owner.consume(second, listing: listingB))

        let back = try XCTUnwrap(owner.begin(listing: listingA, host: hostA))
        XCTAssertNotEqual(back, first)
        XCTAssertFalse(owner.accept(back, listing: listingB, reviewed: true))
        XCTAssertNil(owner.presented)
        let refused = try XCTUnwrap(owner.begin(listing: listingB, host: hostB))
        XCTAssertFalse(owner.accept(refused, listing: listingB, reviewed: false))
        XCTAssertNil(owner.pending)
        XCTAssertNil(owner.presented)
        let latest = try XCTUnwrap(owner.begin(listing: listingB, host: hostB))
        XCTAssertTrue(owner.accept(latest, listing: listingB, reviewed: true))
        XCTAssertFalse(owner.consume(latest, listing: listingA))
        XCTAssertNil(owner.presented)
    }

    func testActualReviewedStackAndMultiDeleteRefuseNewChildBeforeAnyMutation() throws {
        // Both Gallery storage policies use the same real native receipt and
        // reviewed deletion methods called by the production Swift model.
        for keepsEmptyStacks in [false, true] {
            let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
            defer { try? FileManager.default.removeItem(at: root) }
            let store = keepsEmptyStacks
                ? ArtworkStore.openKeepingEmptyStacks(root: root.path)
                : ArtworkStore.open(root: root.path)
            func add(_ folder: String? = nil) throws -> String {
                let dir = store.newFolder(folder: folder)
                let session = CanvasSession(width: 16, height: 12)
                try session.save(dir: dir)
                return dir
            }
            func bytes(_ dir: String) throws -> Data {
                try Data(contentsOf: URL(fileURLWithPath: dir).appendingPathComponent("artwork.json"))
            }
            let loose = try add()
            let a = try add(), b = try add()
            let stack = store.stack(dirs: [a, b])
            let displayed = store.list(folder: nil)
            let shownStack = try XCTUnwrap(displayed.first { $0.dir == stack })
            let shownLoose = try XCTUnwrap(displayed.first { $0.dir == loose })
            XCTAssertEqual(store.list(folder: stack).count, 2)

            let single = try XCTUnwrap(GalleryModel.reviewDeletionRows([shownStack], store: store))
            let multiple = try XCTUnwrap(GalleryModel.reviewDeletionRows([shownLoose, shownStack], store: store))
            let c = try add(stack)
            let members = store.list(folder: stack).map(\.dir)
            XCTAssertEqual(members.count, 3)
            XCTAssertTrue(members.contains(c))
            let all = [loose] + members
            let original = try Dictionary(uniqueKeysWithValues: all.map { ($0, try bytes($0)) })

            // A hidden/unreviewed addition cannot be admitted from the old
            // displayed row or deleted by either old modal. Preflight must
            // refuse the whole initial multi-selection, including loose.
            XCTAssertNil(GalleryModel.reviewDeletionRows([shownStack], store: store))
            XCTAssertEqual(GalleryModel.deleteReviewedRows(single, store: store), .changed)
            XCTAssertEqual(GalleryModel.deleteReviewedRows(multiple, store: store), .changed)
            for dir in all { XCTAssertEqual(try bytes(dir), try XCTUnwrap(original[dir])) }

            let freshStack = try XCTUnwrap(store.list(folder: nil).first { $0.dir == stack })
            let fresh = try XCTUnwrap(GalleryModel.reviewDeletionRows([freshStack], store: store))
            XCTAssertEqual(GalleryModel.deleteReviewedRows(fresh, store: store), .deleted)
            XCTAssertFalse(FileManager.default.fileExists(atPath: stack))
            XCTAssertEqual(try bytes(loose), try XCTUnwrap(original[loose]))
            let freshLoose = try XCTUnwrap(store.list(folder: nil).first { $0.dir == loose })
            let one = try XCTUnwrap(GalleryModel.reviewDeletionRows([freshLoose], store: store))
            XCTAssertEqual(GalleryModel.deleteReviewedRows(one, store: store), .deleted)
            XCTAssertFalse(FileManager.default.fileExists(atPath: loose))
        }
    }
}
