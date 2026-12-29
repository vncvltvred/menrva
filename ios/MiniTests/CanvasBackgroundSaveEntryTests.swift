import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasBackgroundSaveEntryTests: XCTestCase {
    @MainActor
    func testAnotherOpenWaitsForTheExistingLeaveDecision() throws {
        let fm = FileManager.default
        let folder = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let brushes = folder.appendingPathComponent("brushes")
        let artwork = folder.appendingPathComponent("artwork")
        try fm.createDirectory(at: brushes, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: folder) }
        try fm.createDirectory(at: artwork, withIntermediateDirectories: false)
        let session = CanvasSession(width: 16, height: 12)
        _ = session.openBrushes(dir: brushes.path)
        let model = CanvasModel(session: session, dir: artwork.path)
        defer {
            model.stopWatching()
            model.noteTime()
            session.stopAutosave()
        }
        let controller = CanvasViewController(model: model)
        withExtendedLifetime(controller) {
            model.leaveUnsaved = ("Save failed", "Stay or leave")
            var opened = 0
            model.afterLeaving = { opened += 1 }
            // A later URL calls the same onClose after appending to the queue.
            model.onClose()
            XCTAssertFalse(model.canvasInfoLeaving)
            XCTAssertNotNil(model.afterLeaving)
            XCTAssertNotNil(model.leaveUnsaved)
            XCTAssertEqual(opened, 0)

            // Stay clears the decision and drops queued imports.
            model.leaveUnsaved = nil
            model.afterLeaving = nil
            model.leaveWithoutSaving()
            XCTAssertFalse(model.canvasInfoLeaving)
            XCTAssertEqual(opened, 0)
        }
    }

    func testDelayedBackgroundFailureRetryDoesNotPauseForegroundTrackingOrSoundAgain() throws {
        let fm = FileManager.default
        let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        let session = CanvasSession(width: 16, height: 12)
        var sounding = true
        var referencePauses = 0
        var trackingPauses = 0

        func attempt(again: Bool) {
            CanvasBackgroundSaveEntry.pauseIfInitial(again: again) {
                referencePauses += 1
                trackingPauses += 1
                session.setTracking(on: false)
                sounding = false
            }
        }

        session.setTracking(on: true)
        attempt(again: false)
        let away = session.artworkInfo().trackedMs
        Thread.sleep(forTimeInterval: 0.03)
        XCTAssertEqual(session.artworkInfo().trackedMs, away)
        XCTAssertFalse(sounding)

        // willEnterForeground/didBecomeActive restored the native clock
        // and the sound owner. The delayed initial failure now requests a
        // persistence retry, not another background transition.
        sounding = true
        session.setTracking(on: true)
        attempt(again: true)
        Thread.sleep(forTimeInterval: 0.04)
        try session.save(dir: dir.path)
        let active = session.artworkInfo().trackedMs
        XCTAssertGreaterThan(active, away)
        XCTAssertTrue(sounding)
        XCTAssertEqual(referencePauses, 1)
        XCTAssertEqual(trackingPauses, 1)
        let reopened = try CanvasSession.open(dir: dir.path)
        defer { reopened.releaseCanvas() }
        XCTAssertGreaterThan(reopened.artworkInfo().trackedMs, away)
    }

    func testRetryBeforeForegroundDoesNotRestartOrRepeatSuspension() throws {
        let session = CanvasSession(width: 16, height: 12)
        var sound = true
        var pauses = 0
        session.setTracking(on: true)
        func attempt(again: Bool) {
            CanvasBackgroundSaveEntry.pauseIfInitial(again: again) {
                pauses += 1
                session.setTracking(on: false)
                sound = false
            }
        }
        attempt(again: false)
        let stopped = session.artworkInfo().trackedMs
        attempt(again: true)
        Thread.sleep(forTimeInterval: 0.03)
        XCTAssertFalse(sound)
        XCTAssertEqual(session.artworkInfo().trackedMs, stopped)
        XCTAssertEqual(pauses, 1)
        sound = true
        session.setTracking(on: true)
        Thread.sleep(forTimeInterval: 0.04)
        XCTAssertTrue(sound)
        XCTAssertGreaterThan(session.artworkInfo().trackedMs, stopped)
    }
}
