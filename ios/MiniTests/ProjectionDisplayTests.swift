import UIKit
import XCTest
@testable import MenrvaMini

final class ProjectionDisplayTests: XCTestCase {
    @MainActor
    func testLateDisconnectCannotWithdrawReplacementDisplay() {
        let projection = Projection()
        let first = ProjectionView()
        let second = ProjectionView()
        projection.display(first)
        projection.display(second)
        projection.disconnect(first)
        XCTAssertTrue(projection.view === second)
        projection.disconnect(second)
        XCTAssertNil(projection.view)
        projection.display(first)
        projection.disconnect(second)
        XCTAssertTrue(projection.view === first)
    }
}
