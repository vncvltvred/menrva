import SwiftUI
import XCTest
@testable import MenrvaMini

final class FloatingToolbarTests: XCTestCase {
    func testGlassMovesToTheOverlappingMenuOnlyOnSupportedSystems() {
        func surface(available: Bool, covered: Bool) -> ToolbarSurface {
            ToolbarSurface.resolve(
                supportsGlass: available, reduceTransparency: false, panelsSolid: false, behindMenu: covered
            )
        }

        XCTAssertEqual(surface(available: true, covered: false), .glass)
        XCTAssertEqual(surface(available: true, covered: true), .opaque)
        XCTAssertEqual(surface(available: false, covered: false), .legacy)
        XCTAssertEqual(surface(available: false, covered: true), .legacy)
    }

    func testAccessibilityAndSolidPanelsAlwaysOverrideGlassAndLegacyTransparency() {
        for available in [false, true] {
            for covered in [false, true] {
                for (reduced, solid) in [(true, false), (false, true), (true, true)] {
                    XCTAssertEqual(ToolbarSurface.resolve(
                        supportsGlass: available, reduceTransparency: reduced, panelsSolid: solid, behindMenu: covered
                    ), .opaque)
                }
            }
        }
    }

    @MainActor
    func testOpeningAMenuPreservesTheMeasuredToolbarSize() {
        for width in [CGFloat(390), CGFloat(1024)] {
            let layout = ToolbarLayout(screenWidth: width, count: 7, roomy: 89, narrow: 83)
            let expected = CGSize(width: width == 390 ? 374 : 769, height: 126)
            for open in [false, true] {
                let toolbar = FloatingToolbar(layout: layout, menuOpen: open, onBackground: {}) {
                    ToolbarSegment(icon: PcIcons.freeform, label: "Freeform", selected: true) {}
                } buttons: { buttonWidth in
                    ToolbarButton(icon: PcIcons.snapping, label: "Snapping", width: buttonWidth) {}
                }
                let host = UIHostingController(rootView: toolbar)
                XCTAssertEqual(host.sizeThatFits(in: CGSize(width: width, height: 500)), expected)
            }
        }
    }
}
