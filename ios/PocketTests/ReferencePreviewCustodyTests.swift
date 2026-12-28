import Foundation
import UIKit
import XCTest
@testable import MenrvaMini

final class ReferencePreviewCustodyTests: XCTestCase {
    func testCanvasModelCanvasVisitRefusesLateNativeSessionAndCoalescesReads() throws {
        let session = CanvasSession(width: 64, height: 48)
        let other = CanvasSession(width: 64, height: 48)
        var owner = ReferencePreviewReadOwner()
        let first = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        XCTAssertTrue(owner.accepts(first, session: session, currentSource: .canvas))
        XCTAssertFalse(owner.accepts(first, session: other, currentSource: .canvas))

        // A canvas worker remains in flight while the actual preview route is changed twice.
        let oldVisit = owner.visit
        owner.revokeVisit()
        XCTAssertNotEqual(owner.visit, oldVisit)
        XCTAssertFalse(owner.accepts(first, session: session, currentSource: .model))
        XCTAssertNil(owner.begin(session: session, source: .model))
        XCTAssertNil(owner.begin(session: session, source: .model))
        owner.revokeVisit()
        XCTAssertNil(owner.begin(session: session, source: .canvas))
        XCTAssertNil(owner.begin(session: session, source: .canvas))
        XCTAssertFalse(owner.accepts(first, session: session, currentSource: .canvas))

        // Exactly one fresh read follows the retired worker's existing cooldown.
        XCTAssertTrue(owner.finish(first, canRead: true))
        let returned = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        XCTAssertNotEqual(returned, first)
        XCTAssertFalse(owner.finish(first, canRead: true))
        XCTAssertFalse(owner.accepts(first, session: session, currentSource: .canvas))
        XCTAssertTrue(owner.accepts(returned, session: session, currentSource: .canvas))
        XCTAssertFalse(owner.finish(returned, canRead: true))
        XCTAssertFalse(owner.accepts(returned, session: session, currentSource: .canvas))
    }

    func testHiddenRemovedAndNonPreviewRoutesCannotPublishOrRestart() throws {
        let session = CanvasSession(width: 64, height: 48)
        var owner = ReferencePreviewReadOwner()
        XCTAssertNil(ReferenceMode.image.previewSource)
        XCTAssertNil(ReferenceMode.face.previewSource)
        XCTAssertEqual(ReferenceMode.canvas.previewSource, .canvas)
        XCTAssertEqual(ReferenceMode.model.previewSource, .model)

        let held = try XCTUnwrap(owner.begin(session: session, source: .model))
        XCTAssertNil(owner.begin(session: session, source: .model))
        // Image/face and a hidden pane retire the visit, including its queued read.
        owner.revokeVisit()
        XCTAssertFalse(owner.accepts(held, session: session, currentSource: nil))
        XCTAssertFalse(owner.finish(held, canRead: false))

        let hiding = try XCTUnwrap(owner.begin(session: session, source: .model))
        owner.revokeVisit()
        XCTAssertFalse(owner.accepts(hiding, session: session, currentSource: nil))
        owner.revokeVisit()
        XCTAssertNil(owner.begin(session: session, source: .model))
        // A reopened root pane does not accept the preceding visibility visit.
        XCTAssertFalse(owner.accepts(hiding, session: session, currentSource: .model))
        XCTAssertTrue(owner.finish(hiding, canRead: true))

        let visible = try XCTUnwrap(owner.begin(session: session, source: .model))
        XCTAssertTrue(owner.accepts(visible, session: session, currentSource: .model))
        XCTAssertNil(owner.begin(session: session, source: .model))
        // Actual removed-pane admission supplies nil even without a mode change.
        XCTAssertFalse(owner.accepts(visible, session: session, currentSource: nil))
        XCTAssertFalse(owner.finish(visible, canRead: false))

        let fresh = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        XCTAssertFalse(owner.accepts(visible, session: session, currentSource: .model))
        XCTAssertFalse(owner.finish(visible, canRead: true))
        XCTAssertTrue(owner.accepts(fresh, session: session, currentSource: .canvas))
        XCTAssertFalse(owner.finish(fresh, canRead: true))
    }

    func testActualThumbnailImageIsNeverDisplayedAsTheOtherNativeRoute() throws {
        // The same premultiplied RGBA conversion used by the real asynchronous callback.
        let canvas = ThumbnailImage(width: 2, height: 1, rgba: Data([255, 0, 0, 255, 0, 0, 255, 255]))
        let model = ThumbnailImage(width: 1, height: 2, rgba: Data([0, 255, 0, 255, 255, 255, 0, 255]))
        let canvasImage = try XCTUnwrap(CanvasModel.image(canvas))
        let modelImage = try XCTUnwrap(CanvasModel.image(model))
        let session = CanvasSession(width: 64, height: 48)
        var owner = ReferencePreviewReadOwner()
        let canvasRequest = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        let canvasFrame = try XCTUnwrap(owner.frame(
            canvasRequest, session: session, currentSource: .canvas, image: canvasImage, whole: true, side: 2
        ))

        XCTAssertTrue(owner.owns(canvasFrame, session: session, currentSource: ReferenceMode.canvas.previewSource))
        XCTAssertFalse(owner.owns(canvasFrame, session: session, currentSource: ReferenceMode.model.previewSource))
        XCTAssertFalse(owner.owns(canvasFrame, session: session, currentSource: ReferenceMode.image.previewSource))
        XCTAssertTrue(canvasFrame.image === canvasImage)
        XCTAssertEqual(canvasFrame.image.cgImage?.width, 2)
        XCTAssertFalse(owner.finish(canvasRequest, canRead: true))
        owner.revokeVisit()

        let modelRequest = try XCTUnwrap(owner.begin(session: session, source: .model))
        let modelFrame = try XCTUnwrap(owner.frame(
            modelRequest, session: session, currentSource: .model, image: modelImage, whole: false, side: 2
        ))
        XCTAssertFalse(owner.owns(modelFrame, session: session, currentSource: ReferenceMode.canvas.previewSource))
        XCTAssertTrue(owner.owns(modelFrame, session: session, currentSource: ReferenceMode.model.previewSource))
        XCTAssertFalse(owner.owns(modelFrame, session: session, currentSource: ReferenceMode.face.previewSource))
        XCTAssertTrue(modelFrame.image === modelImage)
        XCTAssertEqual(modelFrame.image.cgImage?.height, 2)
        XCTAssertFalse(owner.finish(modelRequest, canRead: true))
    }

    func testAcceptedFrameCannotCrossSourceVisibilityOrSessionVisits() throws {
        let session = CanvasSession(width: 64, height: 48)
        let other = CanvasSession(width: 64, height: 48)
        let red = try XCTUnwrap(CanvasModel.image(ThumbnailImage(width: 1, height: 1, rgba: Data([255, 0, 0, 255]))))
        let blue = try XCTUnwrap(CanvasModel.image(ThumbnailImage(width: 1, height: 1, rgba: Data([0, 0, 255, 255]))))
        var owner = ReferencePreviewReadOwner()
        let first = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        let old = try XCTUnwrap(owner.frame(
            first, session: session, currentSource: .canvas, image: red, whole: true, side: 1
        ))
        XCTAssertTrue(owner.owns(old, session: session, currentSource: .canvas))
        XCTAssertFalse(owner.owns(old, session: other, currentSource: .canvas))
        XCTAssertFalse(owner.finish(first, canRead: true))

        // Ordinary changes in the same visible visit keep the accepted image until a fresh
        // frame arrives, preserving the window's normal continuous feedback.
        let refreshing = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        XCTAssertTrue(owner.owns(old, session: session, currentSource: .canvas))
        XCTAssertTrue(owner.accepts(refreshing, session: session, currentSource: .canvas))
        owner.revokeVisit()
        XCTAssertNil(owner.begin(session: session, source: .model))
        owner.revokeVisit()
        XCTAssertNil(owner.begin(session: session, source: .canvas))
        // The original read is still held, but neither its accepted pixels nor its eventual
        // completion are eligible for this Canvas -> Model -> Canvas visit.
        XCTAssertFalse(owner.owns(old, session: session, currentSource: .canvas))
        XCTAssertNil(owner.frame(
            refreshing, session: session, currentSource: .canvas, image: red, whole: true, side: 1
        ))
        XCTAssertTrue(owner.finish(refreshing, canRead: true))
        let returned = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        let new = try XCTUnwrap(owner.frame(
            returned, session: session, currentSource: .canvas, image: blue, whole: false, side: 1
        ))
        XCTAssertTrue(owner.owns(new, session: session, currentSource: .canvas))
        XCTAssertTrue(new.image === blue)
        XCTAssertFalse(owner.owns(old, session: session, currentSource: .canvas))
        XCTAssertFalse(owner.finish(returned, canRead: true))

        // Hide, then show the very same retained pane. Its last accepted frame also expires.
        owner.revokeVisit()
        XCTAssertFalse(owner.owns(new, session: session, currentSource: nil))
        owner.revokeVisit()
        XCTAssertFalse(owner.owns(new, session: session, currentSource: .canvas))
        let reopened = try XCTUnwrap(owner.begin(session: session, source: .canvas))
        XCTAssertTrue(owner.accepts(reopened, session: session, currentSource: .canvas))
        XCTAssertFalse(owner.finish(reopened, canRead: true))
    }
}
