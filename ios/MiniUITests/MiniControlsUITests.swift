import XCTest

/// Runs only in a Debug Menrva Mini simulator build. The existing ScreenCapture
/// launcher makes a new real CanvasSession in a fresh gallery folder for this test;
/// no saved customer artwork is selected or edited. Target the Mini app, not iPad.
final class MiniControlsUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func start(_ app: XCUIApplication) {
        app.launchArguments += ["-screen", "canvas"]
        app.launch()
        XCTAssertTrue(app.buttons["pocket.paint"].waitForExistence(timeout: 30))
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(app.buttons["pocket.layers"].waitForExistence(timeout: 15))
    }

    private func hit(_ button: XCUIElement) {
        XCTAssertTrue(button.exists)
        XCTAssertTrue(button.isHittable)
        XCTAssertGreaterThanOrEqual(button.frame.width + 0.5, 44)
        XCTAssertGreaterThanOrEqual(button.frame.height + 0.5, 44)
    }

    /// Narrow phones retain the original top actions by panning, not by shrinking their
    /// touch targets. The next action is brought into view before tapping.
    private func top(_ id: String, _ app: XCUIApplication, towardEnd: Bool) {
        let button = app.buttons[id]
        let bar = app.scrollViews["pocket.topBar"]
        for _ in 0..<3 {
            if button.isHittable { break }
            if towardEnd { bar.swipeLeft() } else { bar.swipeRight() }
        }
        hit(button)
        button.tap()
    }

    func testPhoneOutsidePanelDragDismissesWithoutPainting() throws {
        let app = XCUIApplication()
        start(app)
        defer {
            XCUIDevice.shared.orientation = .portrait
            app.terminate()
        }
        // An inherited zero opacity/size must not turn the fresh-stroke positive control into
        // a vacuous pass or false failure. This does not modify the document or its undo history.
        let paint = app.buttons["pocket.paint"]
        if !paint.isSelected { paint.tap() }
        app.sliders["pocket.size"].adjust(toNormalizedSliderPosition: 0.42)
        app.sliders["pocket.opacity"].adjust(toNormalizedSliderPosition: 1.0)
        let undo = app.buttons["pocket.undo"]
        XCTAssertTrue(undo.exists)
        XCTAssertFalse(undo.isEnabled, "fresh fixture must have no paint history")
        let window = app.frame
        app.buttons["pocket.brushes"].tap()
        let done = app.buttons["pocket.panel.done"]
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        let top = app.buttons["pocket.gallery"].frame.maxY
        let bottom = done.frame.minY
        XCTAssertGreaterThanOrEqual(bottom - top, 42, "outside canvas dismissal lane")
        func coordinate(_ y: CGFloat) -> XCUICoordinate {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: (y - window.minY) / window.height))
        }
        // The physical drag goes well beyond a tap's drift, so merely reusing the
        // original iPad tap-to-close handler would allow it to become a stroke.
        coordinate(top + 6).press(forDuration: 0.05, thenDragTo: coordinate(bottom - 6))
        let dismissed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !done.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 5), .completed)
        XCTAssertFalse(undo.isEnabled, "dismissal gesture must not add artwork history")
        // Positive control: the same uncovered drawer now really paints with
        // the native brush, proving no-undo wasn't caused by a dead canvas.
        coordinate(top + 6).press(forDuration: 0.05, thenDragTo: coordinate(bottom - 6))
        let painted = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in undo.exists && undo.isEnabled }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [painted], timeout: 10), .completed)
        print("NATIVE MENRVA MINI OUTSIDE TOUCH EXECUTED")
    }

    func testRecentAndNamedBrushSetsReportExclusiveSelection() throws {
        let app = XCUIApplication()
        start(app)
        defer { app.terminate() }
        app.buttons["pocket.brushes"].tap()
        let recent = app.buttons["pocket.set.recent"]
        XCTAssertTrue(recent.waitForExistence(timeout: 10))
        let sets = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "pocket.set."))
        let named = try XCTUnwrap(sets.allElementsBoundByIndex.first {
            $0.isHittable && $0.identifier != recent.identifier
        })
        hit(recent)
        recent.tap()
        XCTAssertTrue(recent.isSelected)
        XCTAssertFalse(named.isSelected)
        hit(named)
        named.tap()
        XCTAssertTrue(named.isSelected)
        XCTAssertFalse(recent.isSelected)
    }

    func testMiniNativeBrushLayerColourAndRotation() throws {
        let app = XCUIApplication()
        start(app)
        defer {
            XCUIDevice.shared.orientation = .portrait
            app.terminate()
        }

        for id in ["pocket.paint", "pocket.smudge", "pocket.erase", "pocket.brushes", "pocket.layers", "pocket.colors"] {
            hit(app.buttons[id])
        }

        let size = app.sliders["pocket.size"]
        let opacity = app.sliders["pocket.opacity"]
        XCTAssertTrue(size.exists && opacity.exists)
        let oldSize = size.value as? String
        size.adjust(toNormalizedSliderPosition: 0.86)
        if size.value as? String == oldSize { size.adjust(toNormalizedSliderPosition: 0.24) }
        XCTAssertNotEqual(size.value as? String, oldSize)
        let oldOpacity = opacity.value as? String
        opacity.adjust(toNormalizedSliderPosition: 0.38)
        if opacity.value as? String == oldOpacity { opacity.adjust(toNormalizedSliderPosition: 0.82) }
        XCTAssertNotEqual(opacity.value as? String, oldOpacity)

        app.buttons["pocket.brushes"].tap()
        let name = app.staticTexts["pocket.currentBrush"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        let previousName = name.label
        let rows = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "pocket.brush."))
        let candidate = try XCTUnwrap(rows.allElementsBoundByIndex.first(where: { $0.isHittable && !$0.isSelected && $0.label != previousName }))
        hit(candidate)
        candidate.tap()
        XCTAssertNotEqual(name.label, previousName, "selection must be read back from CanvasModel")
        app.buttons["pocket.panel.done"].tap()

        app.buttons["pocket.layers"].tap()
        let count = app.staticTexts["pocket.layers.count"]
        XCTAssertTrue(count.waitForExistence(timeout: 5))
        let initial = try XCTUnwrap(Int(count.label))
        hit(app.buttons["pocket.layers.add"])
        app.buttons["pocket.layers.add"].tap()
        XCTAssertEqual(Int(count.label), initial + 1, "new layer from the native session")
        app.buttons["pocket.panel.done"].tap()
        top("pocket.undo", app, towardEnd: true)
        app.buttons["pocket.layers"].tap()
        XCTAssertEqual(Int(count.label), initial, "Undo came through the actual layer history")
        app.buttons["pocket.panel.done"].tap()

        app.buttons["pocket.colors"].tap()
        let hex = app.textFields["pocket.colors.hex"]
        XCTAssertTrue(hex.waitForExistence(timeout: 5))
        hex.tap()
        let previousHex = hex.value as? String ?? ""
        hex.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: previousHex.count))
        hex.typeText("2A719C")
        let apply = app.buttons["pocket.colors.apply"]
        XCTAssertTrue(apply.isHittable, "the phone keyboard must not bury the commit control")
        apply.tap()
        app.buttons["pocket.panel.done"].tap()
        XCTAssertEqual(app.buttons["pocket.colors"].value as? String, "#2A719C", "native brush RGB read-back")

        top("pocket.actions", app, towardEnd: false)
        XCTAssertTrue(app.descendants(matching: .any)["pocket.panel.advanced"].waitForExistence(timeout: 5))
        app.buttons["pocket.panel.done"].tap()
        top("pocket.hide", app, towardEnd: true)
        let show = app.buttons["pocket.show"]
        XCTAssertTrue(show.waitForExistence(timeout: 5))
        hit(show)
        XCTAssertFalse(app.buttons["pocket.paint"].exists)
        show.tap()

        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.buttons["pocket.paint"].waitForExistence(timeout: 10))
        hit(app.buttons["pocket.paint"])
        XCTAssertLessThan(app.buttons["pocket.gallery"].frame.maxY, app.buttons["pocket.paint"].frame.minY)
        app.buttons["pocket.colors"].tap()
        XCTAssertTrue(app.buttons["pocket.panel.done"].isHittable, "landscape panel has its own bounded header")
        app.buttons["pocket.panel.done"].tap()
        print("NATIVE MENRVA POCKET CONTROLS EXECUTED")
    }
}
