import Foundation
import XCTest
@testable import MenrvaMini

final class LibraryWorkRefreshTests: XCTestCase {
    @MainActor
    func testFailedRemovalCompletionReadsActualNewLibraryAndKeepsFailureNotice() throws {
        let files = FileManager.default
        let folder = files.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try files.createDirectory(at: folder, withIntermediateDirectories: false)
        defer { try? files.removeItem(at: folder) }
        let brushes = folder.appendingPathComponent("brushes", isDirectory: true)
        let artwork = folder.appendingPathComponent("artwork", isDirectory: true)
        try files.createDirectory(at: brushes, withIntermediateDirectories: false)
        try files.createDirectory(at: artwork, withIntermediateDirectories: false)
        let session = CanvasSession(width: 32, height: 32)
        _ = session.openBrushes(dir: brushes.path)
        let original = try XCTUnwrap(session.brushLibraries().first { $0.current }?.id)
        let aPlace = try XCTUnwrap(session.duplicateBrushLibraryById(library: original))
        let a = session.brushLibraries()[Int(aPlace)].id
        let bPlace = try XCTUnwrap(session.duplicateBrushLibraryById(library: a))
        let b = session.brushLibraries()[Int(bPlace)].id
        XCTAssertTrue(session.openBrushLibraryById(library: b))
        let set = try XCTUnwrap(session.brushLibrary().first?.id)
        let brush = try XCTUnwrap(session.newBrushById(set: set))
        XCTAssertTrue(session.renameBrushById(brush: brush, name: "Retained B"))
        XCTAssertTrue(session.selectBrushById(brush: brush))
        session.setBrushSize(slider: 0.375)
        session.setBrushOpacity(slider: 0.625)
        XCTAssertTrue(session.openBrushLibraryById(library: a))
        let model = CanvasModel(session: session, dir: artwork.path)
        defer {
            model.stopWatching()
            model.noteTime()
            session.stopAutosave()
        }
        XCTAssertEqual(model.libraryInUse, a)
        XCTAssertNotEqual(model.currentBrush?.name, "Retained B")
        model.pickedBrushes = [session.currentBrush().id]
        model.renamingBrush = session.currentBrush().id

        // The core fault-injection test independently proves the actual failed
        // removal can leave precisely this native state. Exercise the real
        // hosted completion, not a mock CanvasModel or device claim.
        XCTAssertTrue(session.openBrushLibraryById(library: b))
        let index = brushes.appendingPathComponent("libraries.json")
        let before = try Data(contentsOf: index)
        let failure = "Injected deletion refusal"
        model.finishLibraryWork(ok: false, changed: true, failure: failure)
        XCTAssertEqual(model.libraryInUse, b)
        XCTAssertEqual(model.brushSets, session.brushLibrary())
        XCTAssertEqual(model.currentBrush?.name, "Retained B")
        XCTAssertEqual(model.size, session.info().size)
        XCTAssertEqual(model.opacity, session.info().opacity)
        XCTAssertTrue(model.pickedBrushes.isEmpty)
        XCTAssertNil(model.renamingBrush)
        XCTAssertEqual(model.notice?.text, failure)
        XCTAssertEqual(model.notice?.warning, true)
        XCTAssertTrue(model.brushLibraries.contains { $0.id == a })
        XCTAssertEqual(try Data(contentsOf: index), before)

        // A failure without an active change does not reset a new current
        // brush selection or silently attempt the failed deletion again.
        let newer = session.currentBrush().id
        model.pickedBrushes = [newer]
        model.finishLibraryWork(ok: false, changed: true, failure: failure)
        XCTAssertEqual(model.pickedBrushes, [newer])
        XCTAssertEqual(model.libraryInUse, b)
        XCTAssertEqual(try Data(contentsOf: index), before)
    }
}
