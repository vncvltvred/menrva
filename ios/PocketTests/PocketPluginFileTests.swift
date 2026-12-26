import XCTest
import UniformTypeIdentifiers
import CoreGraphics
import ImageIO
@testable import MenrvaMini

final class PocketPluginFileTests: XCTestCase {
    func testExactlyOnceGateAndNoQueuedSecondPicker() {
        var gate = PocketPluginRequestGate()
        let first = gate.begin()!
        XCTAssertNil(gate.begin())
        XCTAssertFalse(gate.finish(first))
        XCTAssertTrue(gate.take(first))
        XCTAssertFalse(gate.take(first))
        XCTAssertNil(gate.begin())
        XCTAssertTrue(gate.finish(first))
        XCTAssertFalse(gate.finish(first))
        let second = gate.begin()!
        XCTAssertFalse(gate.take(first))
        XCTAssertTrue(gate.take(second))
        XCTAssertTrue(gate.finish(second))
    }

    func testStreamingCopyBoundaryNoPartialOrOverwrite() throws {
        let dir = try PocketPluginTransfer.scratch()
        defer { try? FileManager.default.removeItem(at: dir) }
        let source = dir.appendingPathComponent("original")
        let target = dir.appendingPathComponent("copy")
        let refused = dir.appendingPathComponent("too-big")
        let data = Data((0..<140_000).map { UInt8($0 % 251) })
        try data.write(to: source)
        XCTAssertEqual(try PocketPluginTransfer.copyBounded(from: source, to: target, limit: UInt64(data.count)), UInt64(data.count))
        XCTAssertEqual(try Data(contentsOf: target), data)
        XCTAssertThrowsError(try PocketPluginTransfer.copyBounded(from: source, to: refused, limit: UInt64(data.count - 1)))
        XCTAssertFalse(FileManager.default.fileExists(atPath: refused.path))
        XCTAssertThrowsError(try PocketPluginTransfer.copyBounded(from: source, to: target, limit: UInt64(data.count)))
        XCTAssertEqual(try Data(contentsOf: target), data)
    }

    func testImageSamplingUsesActualFileAndUprightReportedDimensions() throws {
        let dir = try PocketPluginTransfer.scratch()
        defer { try? FileManager.default.removeItem(at: dir) }
        let source = dir.appendingPathComponent("original.jpg")
        let target = dir.appendingPathComponent("sample")
        let context = try XCTUnwrap(CGContext(data: nil, width: 300, height: 200, bitsPerComponent: 8, bytesPerRow: 0,
                                             space: try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB)),
                                             bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(red: 1, green: 0.2, blue: 0.1, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 300, height: 200))
        let destination = try XCTUnwrap(CGImageDestinationCreateWithURL(source as CFURL, UTType.jpeg.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(destination, try XCTUnwrap(context.makeImage()), [kCGImagePropertyOrientation: 6] as CFDictionary)
        XCTAssertTrue(CGImageDestinationFinalize(destination))
        let (hand, bytes) = try PocketPluginTransfer.handed(source, name: "original.jpg", to: target, most: 128, limit: 1 << 20)
        XCTAssertEqual(hand.width, 200)
        XCTAssertEqual(hand.height, 300)
        XCTAssertGreaterThan(bytes, 0)
        let sample = try XCTUnwrap(CGImageSourceCreateWithURL(target as CFURL, nil))
        XCTAssertEqual(CGImageSourceGetType(sample).map { $0 as String }, UTType.png.identifier)
        let decoded = try XCTUnwrap(CGImageSourceCreateImageAtIndex(sample, 0, nil))
        XCTAssertLessThanOrEqual(max(decoded.width, decoded.height), 128)
        XCTAssertLessThan(decoded.width, decoded.height)
        XCTAssertEqual(try Data(contentsOf: target).count, Int(bytes))
    }

    func testPluginExportOwnerAndNoClipboardOrUnboundedDecode() throws {
        let support = try PocketPluginTransfer.scratch()
        defer { try? FileManager.default.removeItem(at: support) }
        let root = support.appendingPathComponent("plugins/a/data")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let source = root.appendingPathComponent("a.txt")
        try Data("test".utf8).write(to: source)
        XCTAssertNotNil(PocketPluginTransfer.ownedExport(plugin: "a", path: source.path, name: "output.txt", support: support))
        XCTAssertNil(PocketPluginTransfer.ownedExport(plugin: "b", path: source.path, name: "output.txt", support: support))
        XCTAssertNil(PocketPluginTransfer.ownedExport(plugin: "a", path: source.path, name: "../escape", support: support))
        let outside = support.appendingPathComponent("secret")
        try Data("secret".utf8).write(to: outside)
        let link = root.appendingPathComponent("linked")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: outside)
        XCTAssertNil(PocketPluginTransfer.ownedExport(plugin: "a", path: link.path, name: "output.txt", support: support))
        let redirected = support.appendingPathComponent("plugins/redirected")
        try FileManager.default.createSymbolicLink(at: redirected, withDestinationURL: root.deletingLastPathComponent())
        XCTAssertNil(PocketPluginTransfer.ownedExport(plugin: "redirected", path: source.path, name: "output.txt", support: support))
        XCTAssertTrue(PocketPluginTransfer.canPick(PluginPick(accept: ["image/*"], from: .photos, many: true, mostSide: 2048)))
        XCTAssertFalse(PocketPluginTransfer.canPick(PluginPick(accept: [], from: .clipboard, many: false, mostSide: nil)))
        XCTAssertFalse(PocketPluginTransfer.canPick(PluginPick(accept: [], from: .files, many: false, mostSide: 16384)))
        XCTAssertEqual(PocketPluginTransfer.types(["image/*", "image/*"]), [.image])
        XCTAssertEqual(PocketPluginTransfer.types(["*/*"]), [.data])
    }
}
