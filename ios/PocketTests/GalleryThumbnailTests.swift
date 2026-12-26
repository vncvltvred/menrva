import CoreGraphics
import Foundation
import ImageIO
import UIKit
import UniformTypeIdentifiers
import XCTest
@testable import MenrvaMini

final class GalleryThumbnailTests: XCTestCase {
    private func key(_ path: String, time: Int64 = 7, version: Int = 4) -> GalleryThumbnailKey {
        GalleryThumbnailKey(artworkDir: path, modifiedMs: time, savedVersion: version)
    }

    func testEqualTimestampStackLeadAndSourceRootAreDifferentTasks() {
        let a = key("/root/stack/first")
        let b = key("/root/stack/second")
        let otherRoot = key("/other/stack/first")
        XCTAssertNotEqual(a, b)
        XCTAssertNotEqual(a, otherRoot)
        XCTAssertEqual(a, key("/root/stack/first"))
        XCTAssertNotEqual(a, key("/root/stack/first", time: 8))
        XCTAssertNotEqual(a, key("/root/stack/first", version: 5))
        XCTAssertEqual(a.filePath, "/root/stack/first/thumbnail.png")
    }

    func testOldLeadNeverShowsOrReplacesNewLeadEvenOnABA() {
        let a = key("/root/stack/first")
        let b = key("/root/stack/second")
        var state = GalleryThumbnailState<Int>()
        let first = state.begin(a)
        XCTAssertTrue(state.finish(first, picture: 1, cancelled: false))
        XCTAssertEqual(state.displayed(for: a), 1)

        // SwiftUI has changed the desired lead but its new .task has not started yet.
        XCTAssertNil(state.displayed(for: b))
        let pendingB = state.begin(b)
        XCTAssertNil(state.displayed(for: b))
        XCTAssertFalse(state.finish(first, picture: 9, cancelled: false))
        XCTAssertTrue(state.finish(pendingB, picture: 2, cancelled: false))
        XCTAssertEqual(state.displayed(for: b), 2)
        XCTAssertNil(state.displayed(for: a))

        let oldA = state.begin(a)
        let secondB = state.begin(b)
        let newestA = state.begin(a)
        XCTAssertNotEqual(oldA, newestA)
        XCTAssertFalse(state.finish(oldA, picture: 91, cancelled: false))
        XCTAssertFalse(state.finish(secondB, picture: 92, cancelled: false))
        XCTAssertFalse(state.finish(newestA, picture: 93, cancelled: true))
        XCTAssertNil(state.displayed(for: a))
        XCTAssertFalse(state.finish(newestA, picture: 3, cancelled: false))
        let retryA = state.begin(a)
        XCTAssertTrue(state.finish(retryA, picture: 3, cancelled: false))
        XCTAssertEqual(state.displayed(for: a), 3)
    }

    func testSameArtworkRefreshKeepsImageUntilCurrentDecodeFinishes() {
        var state = GalleryThumbnailState<Int>()
        let first = key("/root/stack/first")
        let changed = key("/root/stack/first", time: 8)
        let saved = key("/root/stack/first", time: 8, version: 5)
        let initial = state.begin(first)
        XCTAssertTrue(state.finish(initial, picture: 1, cancelled: false))
        XCTAssertEqual(state.displayed(for: changed), 1)
        let older = state.begin(changed)
        let current = state.begin(saved)
        XCTAssertFalse(state.finish(older, picture: 2, cancelled: false))
        XCTAssertEqual(state.displayed(for: saved), 1)
        XCTAssertTrue(state.finish(current, picture: 3, cancelled: false))
        XCTAssertEqual(state.displayed(for: saved), 3)
        let missing = state.begin(saved)
        XCTAssertTrue(state.finish(missing, picture: nil, cancelled: false))
        XCTAssertNil(state.displayed(for: saved))
    }

    private func writeThumbnail(in folder: URL, red: Bool) throws {
        let fm = FileManager.default
        try fm.createDirectory(at: folder, withIntermediateDirectories: true)
        let colorSpace = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        let context = try XCTUnwrap(CGContext(data: nil, width: 2, height: 2, bitsPerComponent: 8,
                                             bytesPerRow: 0, space: colorSpace,
                                             bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(red: red ? 1 : 0, green: 0, blue: red ? 0 : 1, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 2, height: 2))
        let file = folder.appendingPathComponent("thumbnail.png")
        let writer = try XCTUnwrap(CGImageDestinationCreateWithURL(file as CFURL, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(writer, try XCTUnwrap(context.makeImage()), nil)
        XCTAssertTrue(CGImageDestinationFinalize(writer))
        try fm.setAttributes([.modificationDate: Date(timeIntervalSince1970: 1000)], ofItemAtPath: file.path)
    }

    private func pixel(_ picture: UIImage) throws -> [UInt8] {
        let cgImage = try XCTUnwrap(picture.cgImage)
        let colorSpace = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        var rgba = [UInt8](repeating: 0, count: 4)
        try rgba.withUnsafeMutableBytes { bytes in
            let bitmap = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
            let context = try XCTUnwrap(CGContext(data: bytes.baseAddress, width: 1, height: 1,
                                                 bitsPerComponent: 8, bytesPerRow: 4,
                                                 space: colorSpace, bitmapInfo: bitmap))
            context.draw(cgImage, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        }
        return rgba
    }

    func testSharedStackCoverNativeImageRejectsLateEqualTimestampLead() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let red = root.appendingPathComponent("red")
        let blue = root.appendingPathComponent("blue")
        try writeThumbnail(in: red, red: true)
        try writeThumbnail(in: blue, red: false)
        let a = key(red.path, time: 1_000_000)
        let b = key(blue.path, time: 1_000_000)
        var owner = GalleryThumbnailState<UIImage>()
        let pendingA = owner.begin(a)
        let decodedRed = await readGalleryThumbnail(a)
        let redImage = try XCTUnwrap(decodedRed)
        XCTAssertGreaterThan(try pixel(redImage)[0], 200)
        let pendingB = owner.begin(b)
        // This is the actual shared state used by ThumbnailLoader. Until
        // B is accepted, it never supplies A's pixels to any B card.
        XCTAssertNil(owner.displayed(for: b))
        let decodedBlue = await readGalleryThumbnail(b)
        let blueImage = try XCTUnwrap(decodedBlue)
        XCTAssertTrue(owner.finish(pendingB, picture: blueImage, cancelled: false))
        XCTAssertFalse(owner.finish(pendingA, picture: redImage, cancelled: false))
        let shared = try XCTUnwrap(owner.displayed(for: b))
        XCTAssertTrue(shared === blueImage)
        let p = try pixel(shared)
        XCTAssertGreaterThan(p[2], 200)
        XCTAssertLessThan(p[0], 20)
        // A stack's three pure renderers consume this one reference. No
        // path-name/cache-time inference, and no stale A generation.
        XCTAssertNil(owner.displayed(for: a))
        let retryA = owner.begin(a)
        XCTAssertFalse(owner.finish(pendingA, picture: redImage, cancelled: false))
        XCTAssertTrue(owner.finish(retryA, picture: redImage, cancelled: false))
        XCTAssertTrue(owner.displayed(for: a) === redImage)
    }

    func testNativePNGLoadsFromCapturedArtworkRootWithEqualFileTimes() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let first = root.appendingPathComponent("first-root").appendingPathComponent("same-artwork")
        let second = root.appendingPathComponent("second-root").appendingPathComponent("same-artwork")
        try writeThumbnail(in: first, red: true)
        try writeThumbnail(in: second, red: false)
        let a = key(first.path, time: 1_000_000)
        let b = key(second.path, time: 1_000_000)
        XCTAssertNotEqual(a, b)
        let fm = FileManager.default
        XCTAssertEqual(try fm.attributesOfItem(atPath: a.filePath)[.modificationDate] as? Date,
                       try fm.attributesOfItem(atPath: b.filePath)[.modificationDate] as? Date)
        let decodedA = await readGalleryThumbnail(a)
        let decodedB = await readGalleryThumbnail(b)
        let pA = try pixel(XCTUnwrap(decodedA))
        let pB = try pixel(XCTUnwrap(decodedB))
        XCTAssertGreaterThan(pA[0], 200)
        XCTAssertLessThan(pA[2], 20)
        XCTAssertGreaterThan(pB[2], 200)
        XCTAssertLessThan(pB[0], 20)
        let absent = await readGalleryThumbnail(key(root.appendingPathComponent("missing").path))
        XCTAssertNil(absent)
    }
}
