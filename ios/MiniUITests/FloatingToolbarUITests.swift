import XCTest

/// The DEBUG capture routes open a fresh canvas in a disposable Mini simulator.
final class FloatingToolbarUITests: XCTestCase {
    private let app = XCUIApplication()

    private func launch(_ screen: String, arguments: [String]) {
        continueAfterFailure = false
        app.launchArguments = ["-screen", screen, "-AppleLanguages", "(en)", "-AppleLocale", "en_US"] + arguments
        app.launch()
        XCUIDevice.shared.orientation = .landscapeRight
    }

    override func tearDown() {
        app.terminate()
        XCUIDevice.shared.orientation = .portrait
        super.tearDown()
    }

    private func element(_ label: String) -> XCUIElement {
        let element = app.descendants(matching: .any)[label]
        XCTAssertTrue(element.waitForExistence(timeout: 30), label)
        return element
    }

    private func tap(_ label: String) {
        let target = element(label)
        XCTAssertTrue(target.isHittable, label)
        target.tap()
    }

    private func waitForDismissal(_ element: XCUIElement) {
        let gone = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !element.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [gone], timeout: 5), .completed)
    }

    func testTransformMenuCommitsAndKeepsItsButtonInPlace() {
        launch("transform", arguments: ["-interpolation", "bilinear"])
        let frame = element("Bilinear").frame
        tap("Bilinear")
        let title = element("Interpolation")
        tap("Nearest Neighbor")
        waitForDismissal(title)

        let changed = element("Nearest")
        XCTAssertEqual(changed.frame.midX, frame.midX, accuracy: 1)
        XCTAssertEqual(changed.frame.midY, frame.midY, accuracy: 1)
        tap("Nearest")
        tap("Bilinear")
        waitForDismissal(title)
        XCTAssertTrue(element("Bilinear").isHittable)
    }

    func testSelectionOptionsToggleLeavesTheToolbarReachable() {
        launch("selection", arguments: ["-selectionKind", "automatic"])
        tap("Options")
        let sample = element("Sample layer")
        XCTAssertTrue(element("Active layer").isHittable)
        tap("Options")
        waitForDismissal(sample)
        XCTAssertTrue(element("Options").isHittable)
    }
}
