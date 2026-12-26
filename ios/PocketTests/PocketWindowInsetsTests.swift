import Foundation
import XCTest
@testable import MenrvaMini

final class PocketWindowInsetsTests: XCTestCase {
    func testEdgeToEdgeKeyboardObstructionIsNotCountedTwice() {
        XCTAssertEqual(pocketResidualKeyboard(windowHeight: 800, layoutHeight: 800, keyboardHeight: 300), 300)
        XCTAssertEqual(pocketResidualKeyboard(windowHeight: 800, layoutHeight: 500, keyboardHeight: 300), 0)
        XCTAssertEqual(pocketResidualKeyboard(windowHeight: 800, layoutHeight: 650, keyboardHeight: 300), 150)
        XCTAssertEqual(pocketResidualKeyboard(windowHeight: 800, layoutHeight: 800, keyboardHeight: 0), 0)
        XCTAssertEqual(pocketResidualKeyboard(windowHeight: 800, layoutHeight: 800, keyboardHeight: 1000), 800)
        XCTAssertEqual(pocketResidualKeyboard(windowHeight: .nan, layoutHeight: 700, keyboardHeight: 300), 0)
    }

    func testPhoneTargetAndDeepLinkAreIndependentOfThePad() {
        XCTAssertTrue(MenrvaEdition.isPocket)
        XCTAssertTrue(RecentArtwork.isOpenRecent(URL(string: "menrvamini://recent")!))
        XCTAssertTrue(RecentArtwork.isOpenRecent(URL(string: "menrvapocket://recent")!))
        XCTAssertFalse(RecentArtwork.isOpenRecent(URL(string: "hex.vncvltvred.menrva://recent")!))
        XCTAssertFalse(RecentArtwork.isOpenRecent(URL(string: "menrva://recent")!))
        XCTAssertFalse(RecentArtwork.isOpenRecent(URL(string: "procraft://recent")!))
    }
}
