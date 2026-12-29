import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasInfoDiskTests: XCTestCase {
    func testCountsActualProjectEntriesAndRefusesIncompleteOrCancelledWalk() throws {
        let fm = FileManager.default
        let work = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let root = work.appendingPathComponent("art", isDirectory: true)
        let nested = root.appendingPathComponent("frames", isDirectory: true)
        let outside = work.appendingPathComponent("outside", isDirectory: true)
        try fm.createDirectory(at: nested, withIntermediateDirectories: true)
        try fm.createDirectory(at: outside, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: work) }
        try Data(repeating: 0, count: 123).write(to: root.appendingPathComponent("artwork.json"))
        try Data(repeating: 0, count: 17).write(to: nested.appendingPathComponent("frame.png"))
        try Data(repeating: 0, count: 3).write(to: root.appendingPathComponent(".kept"))
        try Data(repeating: 0, count: 1000).write(to: outside.appendingPathComponent("unrelated"))
        let foreign = root.appendingPathComponent("foreign")
        let cycle = nested.appendingPathComponent("cycle")
        try fm.createSymbolicLink(at: foreign, withDestinationURL: outside)
        try fm.createSymbolicLink(at: cycle, withDestinationURL: root)
        // Match the old platform's exact directory fileSize contribution, not the link targets.
        let directoryBytes = try nested.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        let expected = UInt64(143 + directoryBytes)
        let request = CanvasInfoDiskRequest(folder: root.path)
        XCTAssertEqual(request.measure(), expected)
        XCTAssertNil(request.measure(entryLimit: 2))
        XCTAssertNil(request.measure(depthLimit: 1))
        var checks = 0
        XCTAssertNil(request.measure { checks += 1; return checks < 4 })
        request.cancel()
        XCTAssertNil(request.measure())
        XCTAssertFalse(request.accepts(owns: true))
        XCTAssertNil(CanvasInfoDiskRequest(folder: foreign.path).measure())
    }

    func testChangedRootAndOldStatisticsAppearanceCannotPublish() throws {
        let fm = FileManager.default
        let work = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let root = work.appendingPathComponent("art", isDirectory: true)
        let moved = work.appendingPathComponent("old", isDirectory: true)
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: work) }
        try Data(repeating: 0, count: 12).write(to: root.appendingPathComponent("a"))
        let original = CanvasInfoDiskRequest(folder: root.path)
        var checks = 0
        XCTAssertNil(original.measure {
            checks += 1
            if checks == 2 {
                do {
                    try fm.moveItem(at: root, to: moved)
                    try fm.createDirectory(at: root, withIntermediateDirectories: false)
                    try Data(repeating: 0, count: 99).write(to: root.appendingPathComponent("b"))
                } catch {
                    XCTFail("fixture move: \(error)")
                    return false
                }
            }
            return true
        })
        XCTAssertTrue(fm.fileExists(atPath: moved.appendingPathComponent("a").path))
        XCTAssertEqual(CanvasInfoDiskRequest(folder: root.path).measure(), 99)

        var state = CanvasInfoDiskState()
        XCTAssertNil(state.request)
        XCTAssertNil(state.bytes)
        state.select(showing: true, folder: root.path)
        let first = try XCTUnwrap(state.request)
        XCTAssertFalse(state.publish(first, bytes: 12, owns: false))
        XCTAssertTrue(state.publish(first, bytes: 12, owns: true))
        XCTAssertEqual(state.bytes, 12)
        state.select(showing: true, folder: root.path)
        XCTAssertTrue(state.request === first)
        state.select(showing: false, folder: root.path)
        XCTAssertFalse(first.accepts(owns: true))
        XCTAssertNil(state.bytes)
        state.select(showing: true, folder: root.path)
        let next = try XCTUnwrap(state.request)
        XCTAssertFalse(state.publish(first, bytes: 12, owns: true))
        XCTAssertTrue(state.publish(next, bytes: 99, owns: true))
        XCTAssertEqual(state.bytes, 99)
    }
}
