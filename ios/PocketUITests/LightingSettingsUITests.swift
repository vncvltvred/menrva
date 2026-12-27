import XCTest

/// The Debug capture launcher opens a fresh actual OBJ-backed CanvasSession with one central light.
final class LightingSettingsUITests: XCTestCase {
    func testActualConstrainedSettingsScrollsToDuplicateAndDeleteAndReopensOriginalLight() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-screen", "model-light-settings", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        defer {
            XCUIDevice.shared.orientation = .portrait
            app.terminate()
        }
        XCUIDevice.shared.orientation = .landscapeRight
        let title = app.staticTexts["lighting.studio.title"]
        XCTAssertTrue(title.waitForExistence(timeout: 30))
        XCTAssertEqual(title.value as? String, "1")

        let centre = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let scroll = app.scrollViews["lighting.settings.scroll"]
        let delete = app.buttons["lighting.settings.delete"]
        let duplicate = app.buttons["lighting.settings.duplicate"]

        func openCentralLight() {
            centre.tap()
            XCTAssertTrue(scroll.waitForExistence(timeout: 10), "the real projected centre light opens constrained settings")
            XCTAssertFalse(duplicate.isHittable, "Duplicate starts below the short viewport")
            XCTAssertTrue(app.frame.insetBy(dx: -1, dy: -1).contains(scroll.frame))
        }

        func revealActions() {
            for _ in 0 ..< 5 where !duplicate.isHittable || !delete.isHittable {
                // Start in the group's outer padding rather than a slider track.
                let start = scroll.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.85))
                let end = scroll.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.15))
                start.press(forDuration: 0.05, thenDragTo: end)
            }
            for button in [delete, duplicate] {
                XCTAssertTrue(button.exists && button.isHittable)
                XCTAssertTrue(scroll.frame.insetBy(dx: -1, dy: -1).contains(button.frame))
            }
            XCTAssertLessThan(delete.frame.midY, duplicate.frame.midY)
        }

        openCentralLight()
        revealActions()
        duplicate.tap()
        let closed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !scroll.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [closed], timeout: 5), .completed)
        XCTAssertEqual(title.value as? String, "2", "the actual model duplicated its original light")
        // The original remains selectable under its native central light projection.
        openCentralLight()
        revealActions()
        delete.tap()
        let gone = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !scroll.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [gone], timeout: 5), .completed)
        XCTAssertEqual(title.value as? String, "1", "the actual model deleted only the original light")
        print("NATIVE MENRVA MINI CONSTRAINED LIGHT SETTINGS EXECUTED")
    }
}
