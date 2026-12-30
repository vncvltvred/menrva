import XCTest
import UIKit

/// Native iPhone simulator journeys through the actual SwiftUI Mini edition. Each launch
/// uses the app's existing DEBUG GalleryModel-backed seeded capture route, not a mock gallery.
/// Run only on disposable simulator data. No Photos/media permissions or real user files assumed.
final class MiniGalleryUITests: XCTestCase {
    private var app: XCUIApplication!
    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        app = XCUIApplication()
    }

    private func launch(_ screen: String = "gallery") {
        app.launchArguments = ["-screen", screen, "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        let new = app.buttons["pocket.gallery.new"]
        let done = app.buttons["pocket.gallery.done"]
        let close = app.buttons["pocket.gallery.sheet.close"]
        XCTAssertTrue(new.waitForExistence(timeout: 10) || done.exists || close.exists)
    }

    private func reach(_ id: String, tap: Bool = false) {
        let button = app.buttons[id]
        XCTAssertTrue(button.waitForExistence(timeout: 10), id)
        XCTAssertTrue(button.isHittable, id)
        XCTAssertGreaterThanOrEqual(button.frame.width, 44 - 1, id)
        XCTAssertGreaterThanOrEqual(button.frame.height, 44 - 1, id)
        if tap { button.tap() }
    }

    func testRootSelectionAndPortraitLandscapeGalleryCommands() {
        launch()
        reach("pocket.gallery.select")
        reach("pocket.gallery.files")
        reach("pocket.gallery.photo")
        reach("pocket.gallery.new")
        reach("pocket.gallery.about")
        reach("pocket.gallery.select", tap: true)
        reach("pocket.gallery.done")
        let selectingActions = ["preview", "share", "duplicate", "delete"].map { "pocket.gallery.\($0)" }
        for id in selectingActions {
            let button = app.buttons[id]
            XCTAssertTrue(button.waitForExistence(timeout: 5), id)
            XCTAssertFalse(button.isEnabled, id)
        }
        let artwork = app.buttons.matching(identifier: "pocket.gallery.artwork").firstMatch
        XCTAssertTrue(artwork.waitForExistence(timeout: 10))
        artwork.tap()
        for id in selectingActions {
            XCTAssertTrue(app.buttons[id].isEnabled, id)
        }
        reach("pocket.gallery.preview")
        reach("pocket.gallery.share")
        reach("pocket.gallery.duplicate")
        reach("pocket.gallery.delete")
        reach("pocket.gallery.done", tap: true)
        XCUIDevice.shared.orientation = .landscapeLeft
        reach("pocket.gallery.new")
        reach("pocket.gallery.files")
        reach("pocket.gallery.photo")
        XCUIDevice.shared.orientation = .portrait
    }

    func testNewCanvasAndCustomCancelStayReachableInShortViewport() {
        launch()
        reach("pocket.gallery.new", tap: true)
        reach("pocket.gallery.sheet.close")
        reach("pocket.gallery.new.custom", tap: true)
        reach("pocket.custom.cancel")
        reach("pocket.custom.done")
        XCTAssertTrue(app.textFields["pocket.custom.width"].waitForExistence(timeout: 5))
        XCUIDevice.shared.orientation = .landscapeRight
        reach("pocket.custom.cancel", tap: true)
        reach("pocket.gallery.sheet.close", tap: true)
        reach("pocket.gallery.new")
        XCUIDevice.shared.orientation = .portrait
    }

    func testNewCanvasSheetCloseIsOneAccessibleDismissal() {
        launch()
        let closeID = "pocket.gallery.sheet.close"
        let close = app.buttons[closeID]
        let screen = app.buttons["pocket.gallery.new.screen"]
        for _ in 0 ..< 2 {
            reach("pocket.gallery.new", tap: true)
            reach(closeID)
            XCTAssertEqual(app.buttons.matching(identifier: closeID).count, 1)
            XCTAssertEqual(close.label, "Close")
            XCTAssertTrue(close.isEnabled)
            XCTAssertTrue(screen.exists)
            // A point within the existing label's face, not just its center.
            close.coordinate(withNormalizedOffset: CGVector(dx: 0.26, dy: 0.5)).tap()
            reach("pocket.gallery.new")
            XCTAssertFalse(close.exists)
            XCTAssertFalse(screen.exists)
        }
    }

    func testShareFormatsScrollToTailAndCloseWithoutExport() {
        launch("gallery-formats")
        reach("pocket.gallery.sheet.close")
        let native = app.buttons["pocket.gallery.format.ProCraft"]
        XCTAssertTrue(native.waitForExistence(timeout: 5))
        XCTAssertEqual(native.label, "Menrva")
        XCUIDevice.shared.orientation = .landscapeLeft
        // A list containing all real still/animated formats is scrollable; the close action
        // is outside the scroll content and remains reachable in the shortest viewport.
        let list = app.scrollViews["pocket.gallery.sheet.scroll"]
        XCTAssertTrue(list.exists)
        let tail = app.buttons["pocket.gallery.format.Animated HEVC"]
        for _ in 0 ..< 6 where !tail.isHittable { list.swipeUp() }
        XCTAssertTrue(tail.exists && tail.isHittable)
        let closeID = "pocket.gallery.sheet.close"
        reach(closeID)
        XCTAssertEqual(app.buttons.matching(identifier: closeID).count, 1)
        XCTAssertEqual(app.buttons[closeID].label, "Close")
        reach(closeID, tap: true)
        reach("pocket.gallery.done")
        XCTAssertFalse(app.buttons[closeID].exists)
        XCUIDevice.shared.orientation = .portrait
    }

    func testArtworkSwipeActionTargetsAndShareSheetWithoutExport() {
        launch()
        let artwork = app.buttons.matching(identifier: "pocket.gallery.artwork").firstMatch
        XCTAssertTrue(artwork.waitForExistence(timeout: 10))
        XCTAssertTrue(artwork.isHittable)
        artwork.swipeLeft()
        let names = ["Share", "Duplicate", "Earlier copy", "Delete"]
        var frames: [CGRect] = []
        for name in names {
            let matches = app.buttons.matching(NSPredicate(format: "label == %@", name))
            let button = matches.firstMatch
            XCTAssertTrue(button.waitForExistence(timeout: 5), name)
            XCTAssertEqual(matches.count, 1, name)
            XCTAssertTrue(button.isHittable && button.isEnabled, name)
            XCTAssertGreaterThanOrEqual(button.frame.width, 44 - 1, name)
            XCTAssertGreaterThanOrEqual(button.frame.height, 44 - 1, name)
            for earlier in frames {
                XCTAssertTrue(earlier.intersection(button.frame).isEmpty, name)
            }
            frames.append(button.frame)
        }
        app.buttons.matching(NSPredicate(format: "label == %@", "Share")).firstMatch.tap()
        reach("pocket.gallery.sheet.close")
        XCTAssertTrue(app.buttons["pocket.gallery.format.PNG"].exists)
        // No format is selected, so neither an export nor a destructive action is invoked.
        reach("pocket.gallery.sheet.close", tap: true)
        reach("pocket.gallery.new")
        XCTAssertFalse(app.buttons["pocket.gallery.sheet.close"].exists)
    }

    func testNativeFilesAndPhotosPickersCancelWithoutImport() {
        launch()
        reach("pocket.gallery.files", tap: true)
        let cancelFiles = app.buttons.matching(NSPredicate(format: "label == %@ OR label == %@", "Cancel", "Close")).firstMatch
        XCTAssertTrue(cancelFiles.waitForExistence(timeout: 10))
        cancelFiles.tap()
        reach("pocket.gallery.photo", tap: true)
        let cancelPhotos = app.buttons.matching(NSPredicate(format: "label == %@ OR label == %@", "Cancel", "Close")).firstMatch
        XCTAssertTrue(cancelPhotos.waitForExistence(timeout: 10))
        cancelPhotos.tap()
        reach("pocket.gallery.new")
    }

    func testPNGExportReachesSystemShareWithoutSending() {
        launch("gallery-formats")
        reach("pocket.gallery.format.PNG", tap: true)
        let copy = app.buttons["Copy"]
        let save = app.buttons["Save Image"]
        XCTAssertTrue(copy.waitForExistence(timeout: 30) || save.exists,
            "native activity sheet for the exported fixture artwork")
        // No destination/action is invoked. Terminating closes the simulator's test share.
        app.terminate()
    }

    func testActualStackRouteAndBack() {
        launch("gallery-stack")
        reach("pocket.gallery.back")
        let back = app.buttons["pocket.gallery.back"]
        XCTAssertTrue(back.label.hasPrefix("Back, "))
        // The stack-name portion remains part of the same tap target as the chevron.
        back.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5)).tap()
        reach("pocket.gallery.new")
        let wordmark = app.staticTexts["pocket.gallery.wordmark"]
        XCTAssertTrue(wordmark.exists)
        XCTAssertEqual(wordmark.label, "Menrva Mini")
        reach("pocket.gallery.about")
        XCTAssertFalse(back.exists)
    }

    func testAboutHeaderOpensAndClosesInBothOrientations() {
        launch()
        let about = app.buttons["pocket.gallery.about"]
        let close = app.buttons["pocket.gallery.sheet.close"]
        for orientation in [UIDeviceOrientation.portrait, .landscapeLeft] {
            XCUIDevice.shared.orientation = orientation
            reach("pocket.gallery.about")
            XCTAssertEqual(about.label, "About Menrva")
            about.tap()
            reach("pocket.gallery.sheet.close")
            XCTAssertTrue(app.buttons["Start Gallery Recovery"].exists)
            close.tap()
            reach("pocket.gallery.about")
            XCTAssertFalse(close.exists)
        }
        XCUIDevice.shared.orientation = .portrait
    }
}
