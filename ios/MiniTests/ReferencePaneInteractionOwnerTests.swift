import Foundation
import UIKit
import XCTest
@testable import MenrvaMini

final class ReferencePaneInteractionOwnerTests: XCTestCase {
    @MainActor
    func testRetiredPaneGestureCallbacksCannotOverwriteReindexedSurvivor() throws {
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

        var first = session.referenceWindow()
        first.shows = .image
        session.setReferenceWindow(state: first)
        first.shown = true
        first.sized = true
        first.width = 320
        first.height = 180
        first.placed = true
        first.x = 30
        first.y = 40
        first.imageView = ReferenceView(zoom: 2, x: 10, y: 12)
        XCTAssertEqual(session.addReferenceWindow(state: first), 1)
        var second = first
        second.x = 70
        second.y = 90
        second.imageView = ReferenceView(zoom: 3, x: 13, y: 19)
        XCTAssertEqual(session.addReferenceWindow(state: second), 2)
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 1)).image { context in
            context.cgContext.setFillColor(UIColor.red.cgColor)
            context.cgContext.fill(CGRect(x: 0, y: 0, width: 1, height: 1))
            context.cgContext.setFillColor(UIColor.blue.cgColor)
            context.cgContext.fill(CGRect(x: 1, y: 0, width: 1, height: 1))
        }
        let png = try XCTUnwrap(picture.pngData())
        session.setReferencePictureAt(index: 2, png: png)

        // Use the real hosted model and the actual native reference rows, not a mock setter.
        let model = CanvasModel(session: session, dir: artwork.path)
        let tool = model.reference
        defer {
            model.canvasInfoLeaving = true
            tool.cancelPictureImports()
            model.stopWatching()
            model.noteTime()
            session.stopAutosave()
        }
        XCTAssertEqual(tool.windows.count, 3)
        let retired = tool.windows[1]
        let survivor = tool.windows[2]
        let root = tool.windows[0]
        let screen = CGSize(width: 900, height: 800)
        retired.place(on: screen)
        survivor.place(on: screen)
        let rootBefore = session.referenceWindow()
        let survivingState = try XCTUnwrap(session.referenceWindowAt(index: 2))
        let retiredState = retired.state()
        let retiredBars = retired.barsHidden

        // The fading view keeps the old Swift object alive, and the actual native index is reused.
        tool.close(retired)
        XCTAssertFalse(tool.owns(retired))
        XCTAssertTrue(tool.owns(survivor))
        XCTAssertEqual(retired.index, survivor.index)
        XCTAssertEqual(survivor.index, 1)
        XCTAssertEqual(session.referenceWindowCount(), 2)
        XCTAssertEqual(session.referenceWindowAt(index: 1), survivingState)
        XCTAssertEqual(session.referencePictureAt(index: 1), png)
        let sizes = ReferenceSizes(windowWidth: 320, windowHeight: 290, pictureWidth: 2, pictureHeight: 1)
        let lateCallbacks: [() -> Void] = [
            { retired.move(by: CGSize(width: 35, height: 25)) },
            { retired.resize(by: CGSize(width: 40, height: 30), fromLeft: true) },
            { retired.pinch(sizes, from: CGPoint(x: 30, y: 40), to: CGPoint(x: 50, y: 55), spread: 1.2) },
            { retired.fit() },
            { retired.setMode(.face) },
            { retired.toggleBars() },
            { retired.setOn(false) },
            { retired.place(on: CGSize(width: 300, height: 240)) },
            { tool.add(from: retired) },
            { tool.close(retired) },
        ]
        for callback in lateCallbacks {
            callback()
            XCTAssertEqual(session.referenceWindowCount(), 2)
            XCTAssertEqual(session.referenceWindowAt(index: 1), survivingState)
            XCTAssertEqual(session.referencePictureAt(index: 1), png)
            XCTAssertEqual(session.referenceWindow(), rootBefore)
            XCTAssertEqual(retired.state(), retiredState)
            XCTAssertEqual(retired.barsHidden, retiredBars)
        }

        // Starting final save also closes mutation admission on a still-retained pane.
        model.canvasInfoLeaving = true
        survivor.move(by: CGSize(width: 35, height: 25))
        tool.close(survivor)
        XCTAssertTrue(tool.owns(survivor))
        XCTAssertEqual(session.referenceWindowAt(index: 1), survivingState)
        XCTAssertEqual(session.referenceWindowCount(), 2)

        // A surviving owner uses its current index, not the index it was created with.
        model.canvasInfoLeaving = false
        survivor.move(by: CGSize(width: 15, height: 20))
        let moved = try XCTUnwrap(session.referenceWindowAt(index: 1))
        XCTAssertEqual(moved.x, survivingState.x + 15)
        XCTAssertEqual(moved.y, survivingState.y + 20)
        survivor.fit()
        XCTAssertEqual(session.referenceWindowAt(index: 1)?.imageView, ReferenceView(zoom: 1, x: 0, y: 0))
        XCTAssertEqual(session.referencePictureAt(index: 1), png)
        XCTAssertEqual(session.referenceWindow(), rootBefore)
        XCTAssertNil(session.referenceWindowAt(index: 2))

        // The artwork's own pane is hidden, not retired, and can still be shown and hidden.
        tool.setOn(true)
        XCTAssertTrue(session.referenceWindow().shown)
        tool.close(root)
        XCTAssertFalse(session.referenceWindow().shown)
        XCTAssertTrue(tool.owns(root))
        XCTAssertEqual(session.referenceWindowCount(), 2)
    }
}
