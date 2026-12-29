import Foundation
import XCTest
@testable import MenrvaMini

final class CanvasBackgroundSaveEntryTests: XCTestCase {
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
