import XCTest
@testable import MenrvaMini

final class ArtworkTitleTests: XCTestCase {
    func testNativeGalleryOriginProjectsOnlyGeneratedTitle() {
        let raw = "未命名作品"
        let generated = GalleryArtwork(dir: "/generated", name: raw, generatedUntitled: true, width: 8, height: 8, modifiedMs: 1, turns: 0)
        let authored = GalleryArtwork(dir: "/authored", name: raw, generatedUntitled: false, width: 8, height: 8, modifiedMs: 1, turns: 0)
        XCTAssertEqual(generated.name, raw)
        XCTAssertEqual(authored.name, raw)
        XCTAssertEqual(generated.displayName, tr("Untitled Artwork"))
        XCTAssertEqual(authored.displayName, raw)
        XCTAssertEqual(exportFileName(name: generated.name, package: false), exportFileName(name: authored.name, package: false))
    }
}
