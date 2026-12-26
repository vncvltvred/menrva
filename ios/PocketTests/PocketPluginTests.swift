import XCTest
import SwiftUI
@testable import MenrvaMini

final class PocketPluginTests: XCTestCase {
    func testPortraitAndLandscapeRoomKeepsHeaderAndBodyReachable() {
        let portrait = PocketPluginRoom(screen: CGSize(width: 375, height: 812),
                                        insets: EdgeInsets(top: 44, leading: 0, bottom: 34, trailing: 0))
        XCTAssertEqual(portrait.rect, CGRect(x: 8, y: 52, width: 359, height: 718))
        XCTAssertEqual(portrait.rows(expanded: true), CGSize(width: 359, height: 718))
        XCTAssertLessThan(portrait.rows(expanded: false).height, portrait.rect.height)
        let landscape = PocketPluginRoom(screen: CGSize(width: 812, height: 375),
                                         insets: EdgeInsets(top: 0, leading: 44, bottom: 21, trailing: 44))
        XCTAssertEqual(landscape.rect, CGRect(x: 52, y: 8, width: 708, height: 338))
        XCTAssertEqual(landscape.rows(expanded: false), CGSize(width: 560, height: 338))
        let page = PocketPluginRoom.contentSize(asked: CGSize(width: 2000, height: 2000), room: landscape.rows(expanded: true))
        XCTAssertEqual(page, CGSize(width: 540, height: 266))
        XCTAssertEqual(PocketPluginRoom.contentSize(asked: CGSize(width: .infinity, height: -3), room: landscape.rect.size),
                       CGSize(width: 1, height: 1))
    }

    func testPanelTargetsStayAtLeast44PhysicalPointsAcrossSupportedPluginScales() {
        for scale in [CGFloat(0.5), 0.75, 1, 1.25, 2] {
            let target = PocketPluginRoom.hitTarget(scale: scale)
            XCTAssertGreaterThanOrEqual(target, 44)
            XCTAssertGreaterThanOrEqual(target * scale + 0.0001, 44)
        }
        XCTAssertEqual(PocketPluginRoom.hitTarget(scale: 0.5), 88)
        XCTAssertEqual(PocketPluginRoom.hitTarget(scale: .infinity), 44)
        let room = CGSize(width: 500, height: 650)
        XCTAssertEqual(PocketPluginRoom.contentSize(asked: room, room: room, headerHeight: 88),
                       CGSize(width: 480, height: 542))
    }

    func testRingUsesExactRowsOrFallsBackWithoutUnreachableTargets() {
        let simple: [PanelRow] = [.colours(label: "Colours", colours: [1, 2, 3, 4, 5, 6], chosen: 2)]
        XCTAssertEqual(pocketPluginRingScale(simple, room: CGSize(width: 343, height: 700), hit: 44), 1)
        let dense: [PanelRow] = [.colours(label: "Colours", colours: Array(0..<12), chosen: 11)]
        XCTAssertNil(pocketPluginRingScale(dense, room: CGSize(width: 343, height: 700), hit: 44))
        XCTAssertNil(pocketPluginRingScale(simple + simple + simple, room: CGSize(width: 240, height: 300), hit: 44))
        XCTAssertNil(pocketPluginRingScale([.text(text: "No ring row")], room: CGSize(width: 343, height: 700), hit: 44))
        XCTAssertNil(pocketPluginRingScale([], room: CGSize(width: 343, height: 700), hit: 44))
    }
}
