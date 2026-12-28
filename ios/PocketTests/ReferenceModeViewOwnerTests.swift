import Foundation
import UIKit
import XCTest
@testable import MenrvaMini

final class ReferenceModeViewOwnerTests: XCTestCase {
    @MainActor
    func testModelFitPreservesNativeCanvasViewAndImportedPictureAndRetiresPriorHold() throws {
        let files = FileManager.default
        let folder = files.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try files.createDirectory(at: folder, withIntermediateDirectories: false)
        defer { try? files.removeItem(at: folder) }

        // The actual native OBJ importer, with a texture set for the model's Reference route.
        let obj = """
        v -1 -1 -1
        v 1 -1 -1
        v 1 1 -1
        v -1 1 -1
        v -1 -1 1
        v 1 -1 1
        v 1 1 1
        v -1 1 1
        vt 0 0
        vt 1 0
        vt 1 1
        vt 0 1
        f 1/1 4/4 3/3 2/2
        f 5/1 6/2 7/3 8/4
        f 4/1 8/2 7/3 3/4
        f 1/1 2/2 6/3 5/4
        f 2/1 3/2 7/3 6/4
        f 1/1 5/2 8/3 4/4
        """
        let session = try CanvasSession.openModel(
            file: Data(obj.utf8), fileName: "reference.obj", files: [], name: "Reference", textureSize: 64
        )
        XCTAssertNotNil(session.modelInfo())
        let brushes = folder.appendingPathComponent("brushes", isDirectory: true)
        let artwork = folder.appendingPathComponent("artwork", isDirectory: true)
        try files.createDirectory(at: brushes, withIntermediateDirectories: false)
        try files.createDirectory(at: artwork, withIntermediateDirectories: false)
        _ = session.openBrushes(dir: brushes.path)

        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 1), format: format).image { context in
            context.cgContext.setFillColor(UIColor.red.cgColor)
            context.cgContext.fill(CGRect(x: 0, y: 0, width: 1, height: 1))
            context.cgContext.setFillColor(UIColor.blue.cgColor)
            context.cgContext.fill(CGRect(x: 1, y: 0, width: 1, height: 1))
        }
        let png = try XCTUnwrap(picture.pngData())
        let prepared = try XCTUnwrap(session.prepareReferencePicturePng(png: png))
        XCTAssertTrue(session.commitPreparedReferencePictureAt(index: 0, prepared: prepared))
        let acceptedPNG = try XCTUnwrap(session.referencePictureAt(index: 0))
        let accepted = try XCTUnwrap(UIImage(data: acceptedPNG))
        let canvasView = ReferenceView(zoom: 2, x: 12, y: -9)
        let photoView = ReferenceView(zoom: 3, x: -7, y: 5)
        let fitted = ReferenceView(zoom: 1, x: 0, y: 0)
        var state = session.referenceWindow()
        state.shown = true
        state.shows = .image
        state.canvasView = canvasView
        state.imageView = photoView
        session.setReferenceWindow(state: state)

        let model = CanvasModel(session: session, dir: artwork.path)
        let tool = model.reference
        let pane = try XCTUnwrap(tool.windows.first)
        let original = model.colorRgb()
        defer {
            model.setRgb(original)
            model.canvasInfoLeaving = true
            tool.cancelPictureImports()
            model.stopWatching()
            model.noteTime()
            session.stopAutosave()
        }

        XCTAssertEqual(pane.view, photoView)
        model.setRgb(0x00FF00)
        model.pickNext = true
        let hold = UUID()
        XCTAssertTrue(model.beginReferencePick(from: pane, gesture: hold))
        pane.pick(accepted, [0, 0, 1], at: .zero, pen: false, gesture: hold)
        XCTAssertEqual(model.picking?.rgb, 0xFF0000)

        // The model's already-fitted square preview cannot inherit the 2D canvas projection.
        pane.setMode(.model)
        XCTAssertEqual(session.referenceWindow().shows, .model)
        XCTAssertEqual(pane.view, fitted)
        XCTAssertNil(model.picking)
        pane.fit()
        XCTAssertTrue(pane.barsHidden)
        XCTAssertEqual(pane.view, fitted)
        XCTAssertEqual(session.referenceWindow().canvasView, canvasView)
        XCTAssertEqual(session.referenceWindow().imageView, photoView)
        XCTAssertEqual(session.referencePictureAt(index: 0), acceptedPNG)

        // Returning to the photo does not revive the retired hold or change imported bytes.
        pane.setMode(.image)
        XCTAssertEqual(pane.view, photoView)
        pane.pick(accepted, [0, 0, 1], at: .zero, pen: false, gesture: hold)
        model.finishReferencePick(from: pane, gesture: hold, commit: true)
        XCTAssertNil(model.picking)
        XCTAssertEqual(model.colorRgb(), 0x00FF00)
        XCTAssertEqual(session.color(), [0, 1, 0])
        XCTAssertEqual(session.referencePictureAt(index: 0), acceptedPNG)

        // Both real 2D fits still change only their own native saved transform.
        pane.setMode(.canvas)
        XCTAssertEqual(pane.view, canvasView)
        pane.fit()
        XCTAssertEqual(session.referenceWindow().canvasView, fitted)
        XCTAssertEqual(session.referenceWindow().imageView, photoView)
        pane.setMode(.image)
        XCTAssertEqual(pane.view, photoView)
        pane.fit()
        XCTAssertEqual(session.referenceWindow().canvasView, fitted)
        XCTAssertEqual(session.referenceWindow().imageView, fitted)
        XCTAssertEqual(session.referencePictureAt(index: 0), acceptedPNG)
    }
}
