import Foundation
import UIKit
import XCTest
@testable import MenrvaMini

final class ReferenceEyedropperOwnerTests: XCTestCase {
    @MainActor
    func testRetiredAndCancelledReferenceHoldsCannotTakeAnotherOwnersNativeColour() throws {
        let files = FileManager.default
        let folder = files.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try files.createDirectory(at: folder, withIntermediateDirectories: false)
        defer { try? files.removeItem(at: folder) }

        let session = CanvasSession(width: 64, height: 48)
        let brushes = folder.appendingPathComponent("brushes", isDirectory: true)
        let artwork = folder.appendingPathComponent("artwork", isDirectory: true)
        try files.createDirectory(at: brushes, withIntermediateDirectories: false)
        try files.createDirectory(at: artwork, withIntermediateDirectories: false)
        _ = session.openBrushes(dir: brushes.path)
        var state = session.referenceWindow()
        state.shows = .image
        session.setReferenceWindow(state: state)
        state.shown = true
        XCTAssertEqual(session.addReferenceWindow(state: state), 1)
        XCTAssertEqual(session.addReferenceWindow(state: state), 2)

        // A real session, actual retained panes and the same image conversion/pixel sample as the UI.
        let model = CanvasModel(session: session, dir: artwork.path)
        let tool = model.reference
        let original = model.colorRgb()
        defer {
            model.setRgb(original)
            model.canvasInfoLeaving = true
            tool.cancelPictureImports()
            model.stopWatching()
            model.noteTime()
            session.stopAutosave()
        }
        let red = try XCTUnwrap(CanvasModel.image(ThumbnailImage(width: 1, height: 1, rgba: Data([255, 0, 0, 255]))))
        let green = try XCTUnwrap(CanvasModel.image(ThumbnailImage(width: 1, height: 1, rgba: Data([0, 255, 0, 255]))))
        let blue = try XCTUnwrap(CanvasModel.image(ThumbnailImage(width: 1, height: 1, rgba: Data([0, 0, 255, 255]))))
        XCTAssertEqual(tool.windows.count, 3)
        let retired = tool.windows[1]
        let survivor = tool.windows[2]
        let root = tool.windows[0]
        func sample(_ pane: ReferencePane, _ image: UIImage, _ hold: UUID) {
            pane.pick(image, [0, 0, 1], at: .zero, pen: false, gesture: hold)
        }

        model.setRgb(0x00FF00)
        model.pickNext = true
        let a = UUID(), b = UUID()
        XCTAssertTrue(model.beginReferencePick(from: retired, gesture: a))
        sample(retired, red, a)
        XCTAssertEqual(model.picking?.rgb, 0xFF0000)
        XCTAssertTrue(model.beginReferencePick(from: survivor, gesture: b))
        sample(survivor, blue, b)
        XCTAssertEqual(model.picking?.rgb, 0x0000FF)

        // A closes and its index is reused by B while B's own loupe is open.
        tool.close(retired)
        XCTAssertEqual(retired.index, survivor.index)
        XCTAssertFalse(tool.owns(retired))
        XCTAssertTrue(tool.owns(survivor))
        sample(retired, red, a)
        model.finishReferencePick(from: retired, gesture: a, commit: true)
        model.finishReferencePick(from: retired, gesture: a, commit: false)
        XCTAssertFalse(model.beginReferencePick(from: retired, gesture: UUID()))
        // Late canvas terminal commands likewise cannot finish or clear a Reference hold.
        model.finishPick()
        model.cancelPick()
        XCTAssertEqual(model.picking?.rgb, 0x0000FF)
        XCTAssertTrue(model.pickNext)
        XCTAssertEqual(model.colorRgb(), 0x00FF00)
        XCTAssertEqual(session.color(), [0, 1, 0])

        model.finishReferencePick(from: survivor, gesture: b, commit: true)
        XCTAssertNil(model.picking)
        XCTAssertFalse(model.pickNext)
        XCTAssertEqual(model.colorRgb(), 0x0000FF)
        XCTAssertEqual(session.color(), [0, 0, 1])

        // An older hold of the very same pane cannot finish the newer one. Cancellation never
        // commits the shown sample; its delayed End has also lost ownership.
        let old = UUID(), newer = UUID()
        XCTAssertTrue(model.beginReferencePick(from: survivor, gesture: old))
        sample(survivor, red, old)
        XCTAssertTrue(model.beginReferencePick(from: survivor, gesture: newer))
        sample(survivor, green, newer)
        sample(survivor, red, old)
        model.finishReferencePick(from: survivor, gesture: old, commit: true)
        XCTAssertEqual(model.picking?.rgb, 0x00FF00)
        XCTAssertEqual(session.color(), [0, 0, 1])
        model.finishReferencePick(from: survivor, gesture: newer, commit: false)
        model.finishReferencePick(from: survivor, gesture: newer, commit: true)
        XCTAssertNil(model.picking)
        XCTAssertEqual(session.color(), [0, 0, 1])

        // A route change or root hide cancels the actual pane's old hold; reusing the same retained
        // object on the next visit does not revive it.
        let beforeMode = UUID()
        XCTAssertTrue(model.beginReferencePick(from: survivor, gesture: beforeMode))
        sample(survivor, red, beforeMode)
        survivor.setMode(.face)
        survivor.setMode(.image)
        sample(survivor, red, beforeMode)
        model.finishReferencePick(from: survivor, gesture: beforeMode, commit: true)
        XCTAssertNil(model.picking)
        XCTAssertEqual(session.color(), [0, 0, 1])

        tool.setOn(true)
        let beforeHide = UUID()
        XCTAssertTrue(model.beginReferencePick(from: root, gesture: beforeHide))
        sample(root, red, beforeHide)
        tool.close(root)
        tool.setOn(true)
        model.finishReferencePick(from: root, gesture: beforeHide, commit: true)
        XCTAssertNil(model.picking)
        XCTAssertEqual(session.color(), [0, 0, 1])

        // The real native canvas command takes ownership from the Reference. A late Reference end
        // cannot finish that CanvasPick, and an active canvas hold refuses a new Reference hold.
        let beforeCanvas = UUID()
        XCTAssertTrue(model.beginReferencePick(from: survivor, gesture: beforeCanvas))
        sample(survivor, red, beforeCanvas)
        model.pickNext = true
        model.pick(x: 4, y: 4)
        XCTAssertEqual(model.picking?.fromReference, false)
        model.finishReferencePick(from: survivor, gesture: beforeCanvas, commit: true)
        XCTAssertEqual(model.picking?.fromReference, false)
        XCTAssertTrue(model.pickNext)
        XCTAssertEqual(session.color(), [0, 0, 1])
        XCTAssertFalse(model.beginReferencePick(from: survivor, gesture: UUID()))
        model.cancelPick()
        XCTAssertNil(model.picking)

        // A final-save boundary cannot commit an unaccepted held reference color.
        let beforeSave = UUID()
        XCTAssertTrue(model.beginReferencePick(from: survivor, gesture: beforeSave))
        sample(survivor, red, beforeSave)
        model.canvasInfoLeaving = true
        model.finishReferencePick(from: survivor, gesture: beforeSave, commit: true)
        XCTAssertNil(model.picking)
        XCTAssertEqual(session.color(), [0, 0, 1])
        XCTAssertEqual(model.colorRgb(), 0x0000FF)
    }
}
