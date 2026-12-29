import Foundation
import XCTest
@testable import MenrvaMini

final class MiniWindowInsetsTests: XCTestCase {
    func testEdgeToEdgeKeyboardObstructionIsNotCountedTwice() {
        XCTAssertEqual(miniResidualKeyboard(windowHeight: 800, layoutHeight: 800, keyboardHeight: 300), 300)
        XCTAssertEqual(miniResidualKeyboard(windowHeight: 800, layoutHeight: 500, keyboardHeight: 300), 0)
        XCTAssertEqual(miniResidualKeyboard(windowHeight: 800, layoutHeight: 650, keyboardHeight: 300), 150)
        XCTAssertEqual(miniResidualKeyboard(windowHeight: 800, layoutHeight: 800, keyboardHeight: 0), 0)
        XCTAssertEqual(miniResidualKeyboard(windowHeight: 800, layoutHeight: 800, keyboardHeight: 1000), 800)
        XCTAssertEqual(miniResidualKeyboard(windowHeight: .nan, layoutHeight: 700, keyboardHeight: 300), 0)
    }

    func testPhoneTargetAndDeepLinkAreIndependentOfThePad() {
        XCTAssertTrue(MenrvaEdition.isMini)
        XCTAssertTrue(RecentArtwork.isOpenRecent(URL(string: "menrvamini://recent")!))
        XCTAssertTrue(RecentArtwork.isOpenRecent(URL(string: "menrvapocket://recent")!))
        XCTAssertFalse(RecentArtwork.isOpenRecent(URL(string: "hex.vncvltvred.menrva://recent")!))
        XCTAssertFalse(RecentArtwork.isOpenRecent(URL(string: "menrva://recent")!))
        XCTAssertFalse(RecentArtwork.isOpenRecent(URL(string: "procraft://recent")!))
    }
}
