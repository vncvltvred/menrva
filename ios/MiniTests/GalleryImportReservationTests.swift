import Foundation
import XCTest
@testable import MenrvaMini

final class GalleryImportReservationTests: XCTestCase {
    func testFailedImportCanRetireOnlyOriginalEmptyReservationOnBothPolicies() throws {
        let fm = FileManager.default
        for keepEmpty in [false, true] {
            let base = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            let root = base.appendingPathComponent("gallery")
            try fm.createDirectory(at: root, withIntermediateDirectories: true)
            defer { try? fm.removeItem(at: base) }
            let store = keepEmpty ? ArtworkStore.openKeepingEmptyStacks(root: root.path) : ArtworkStore.open(root: root.path)
            let destination = try XCTUnwrap(store.captureNewArtworkDestination(folder: nil))

            let empty = try XCTUnwrap(GalleryImportReservation(store: store, destination: destination))
            let emptyPath = try XCTUnwrap(empty.path())
            empty.finish()
            XCTAssertFalse(fm.fileExists(atPath: emptyPath))
            XCTAssertNil(empty.path())
            empty.finish()

            let partial = try XCTUnwrap(GalleryImportReservation(store: store, destination: destination))
            let partialPath = URL(fileURLWithPath: try XCTUnwrap(partial.path()))
            let unknown = partialPath.appendingPathComponent("unknown")
            let bytes = Data("unrelated or recoverable".utf8)
            try bytes.write(to: unknown)
            partial.finish()
            XCTAssertEqual(try Data(contentsOf: unknown), bytes)

            let failed = try XCTUnwrap(GalleryImportReservation(store: store, destination: destination))
            let replaced = URL(fileURLWithPath: try XCTUnwrap(failed.path()))
            let retired = base.appendingPathComponent("retired")
            try fm.moveItem(at: replaced, to: retired)
            try fm.createDirectory(at: replaced, withIntermediateDirectories: false)
            let sentinel = replaced.appendingPathComponent("unknown")
            try bytes.write(to: sentinel)
            XCTAssertNil(failed.path())
            failed.finish()
            XCTAssertEqual(try Data(contentsOf: sentinel), bytes)
            XCTAssertTrue(fm.fileExists(atPath: retired.appendingPathComponent("unsaved.new").path))
        }
    }

    func testPackageReviewReusesExactManifestAndRefusesSameDirectoryReplacement() throws {
        let fm = FileManager.default
        let base = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let root = base.appendingPathComponent("gallery")
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: base) }
        let store = ArtworkStore.openKeepingEmptyStacks(root: root.path)
        let destination = try XCTUnwrap(store.captureNewArtworkDestination(folder: nil))
        let reservation = try XCTUnwrap(GalleryImportReservation(store: store, destination: destination))
        let path = try XCTUnwrap(reservation.path())
        let dir = URL(fileURLWithPath: path)
        do {
            let session = CanvasSession(width: 16, height: 12)
            try session.save(dir: path)
        }
        let reviewed = try XCTUnwrap(reservation.reviewPublished())
        XCTAssertTrue(try XCTUnwrap(reservation.publication()) === reviewed)
        let doc = dir.appendingPathComponent("artwork.json")
        let original = try Data(contentsOf: doc)
        var replacement = try XCTUnwrap(JSONSerialization.jsonObject(with: original) as? [String: Any])
        replacement["name"] = "Replacement manifest"
        let changed = try JSONSerialization.data(withJSONObject: replacement)
        let retired = base.appendingPathComponent("original-document")
        try fm.moveItem(at: doc, to: retired)
        try changed.write(to: doc)
        XCTAssertFalse(store.mobileOpenCurrent(review: reviewed))
        XCTAssertNil(reservation.publication())
        XCTAssertNil(reservation.reviewPublished())
        reservation.finish()
        XCTAssertEqual(try Data(contentsOf: retired), original)
        XCTAssertEqual(try Data(contentsOf: doc), changed)
        // The replacement is a valid ordinary Gallery entry, just not the
        // package import's previously admitted publication.
        let ordinary = try XCTUnwrap(store.captureMobileOpenAt(dir: path))
        XCTAssertEqual(ordinary.artwork().name, "Replacement manifest")
        XCTAssertTrue(store.mobileOpenCurrent(review: ordinary))
    }

    func testConfirmedActualPublicationSurvivesFinishAndCannotOpenReplacement() throws {
        let fm = FileManager.default
        let base = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let root = base.appendingPathComponent("gallery")
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: base) }
        let store = ArtworkStore.openKeepingEmptyStacks(root: root.path)
        let destination = try XCTUnwrap(store.captureNewArtworkDestination(folder: nil))
        let reservation = try XCTUnwrap(GalleryImportReservation(store: store, destination: destination))
        let path = try XCTUnwrap(reservation.path())
        let dir = URL(fileURLWithPath: path)
        do {
            let session = CanvasSession(width: 16, height: 12)
            try session.save(dir: path)
        }
        let review = try XCTUnwrap(reservation.publication())
        reservation.finish()
        XCTAssertNil(reservation.path())
        XCTAssertTrue(store.mobileOpenCurrent(review: review))
        let doc = dir.appendingPathComponent("artwork.json")
        let bytes = try Data(contentsOf: doc)
        let retired = base.appendingPathComponent("original")
        try fm.moveItem(at: dir, to: retired)
        try fm.createDirectory(at: dir, withIntermediateDirectories: false)
        try bytes.write(to: doc)
        let sentinel = dir.appendingPathComponent("sentinel")
        try Data("new owner".utf8).write(to: sentinel)
        XCTAssertFalse(store.mobileOpenCurrent(review: review))
        reservation.finish()
        XCTAssertEqual(try Data(contentsOf: doc), bytes)
        XCTAssertEqual(try Data(contentsOf: retired.appendingPathComponent("artwork.json")), bytes)
        XCTAssertEqual(try Data(contentsOf: sentinel), Data("new owner".utf8))
    }
}
