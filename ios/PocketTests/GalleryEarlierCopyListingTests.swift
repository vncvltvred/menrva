import XCTest
@testable import MenrvaMini

final class GalleryEarlierCopyListingTests: XCTestCase {
    func testEqualLookingReloadAndChangedMetadataCannotInheritAnEarlierCopyQuestion() {
        var owner = GalleryEarlierCopyListing()
        let art = GalleryArtwork(dir: "/gallery/a", name: "A", generatedUntitled: false, width: 16, height: 16, modifiedMs: 7, turns: 0)
        let original = owner.id
        XCTAssertTrue(owner.owns(art, listing: original, artworks: [art]))
        let renamed = GalleryArtwork(dir: art.dir, name: "B", generatedUntitled: false, width: 16, height: 16, modifiedMs: 7, turns: 0)
        XCTAssertFalse(owner.owns(art, listing: original, artworks: [renamed]))
        owner.published()
        XCTAssertFalse(owner.owns(art, listing: original, artworks: [art]))
        let latest = owner.id
        XCTAssertTrue(owner.owns(art, listing: latest, artworks: [art]))
        owner.published()
        XCTAssertFalse(owner.owns(art, listing: latest, artworks: [art]))
        XCTAssertTrue(owner.owns(art, listing: owner.id, artworks: [art]))
    }
}
