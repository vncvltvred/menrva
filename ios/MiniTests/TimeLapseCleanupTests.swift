import Foundation
import XCTest
@testable import MenrvaMini

final class TimeLapseCleanupTests: XCTestCase {
    func testActualAVAssetReaderCompleteProofAndEarlyStopRetainsOriginals() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("menrva-cleanup-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let lapse = TimeLapse(artwork: root.path)
        let colors: [[UInt8]] = [[240,20,20,255],[20,240,20,255],[20,20,240,255]]
        for color in colors {
            let rgba = Data((0..<64*64).flatMap { _ in color })
            XCTAssertTrue(lapse.keepFrame(rgba: rgba, width: 64, height: 64))
        }
        let originals = try (0..<3).map { i in URL(fileURLWithPath: try XCTUnwrap(lapse.frameFile(i: UInt32(i)))) }
        let bytes = try originals.map { try Data(contentsOf: $0) }
        let plan = try XCTUnwrap(lapse.segmentPlan())
        // Actual independent ffmpeg7.1.6 H.264 64x64, three simple RGB
        // color frames, each independently witnessed as exact-size decode.
        let movie = try XCTUnwrap(Data(base64Encoded: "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"))
        try movie.write(to: URL(fileURLWithPath: plan.path))
        XCTAssertNil(lapse.segmentMade(plan: plan, width: 64, height: 64, made: true))
        XCTAssertEqual(lapse.clips().count, 1)
        let clip = try XCTUnwrap(lapse.clips().first)
        let partial = try XCTUnwrap(lapse.clipCleanup())
        let entry = try XCTUnwrap(partial.clips().first)
        var checks = 0
        XCTAssertFalse(ArtworkTimeLapse.verifyCleanupClip(entry, ordinal: 0, receipt: partial, going: {
            checks += 1
            return checks < 3
        }))
        XCTAssertEqual(partial.commit(), 0)
        for (path, data) in zip(originals, bytes) { XCTAssertEqual(try Data(contentsOf: path), data) }
        let complete = try XCTUnwrap(lapse.clipCleanup())
        let actual = try XCTUnwrap(complete.clips().first)
        XCTAssertTrue(ArtworkTimeLapse.verifyCleanupClip(actual, ordinal: 0, receipt: complete, going: { true }))
        XCTAssertEqual(complete.commit(), 3)
        XCTAssertTrue(originals.allSatisfy { !FileManager.default.fileExists(atPath: $0.path) })
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: clip.path)), movie)
        XCTAssertEqual(lapse.count(), 3)
    }
}
