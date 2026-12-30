import Foundation
import UniformTypeIdentifiers
import XCTest
@testable import MenrvaMini

/// Hosted on the real Mini target: check its actual generated plist and registered types.
final class MiniDocumentIdentityTests: XCTestCase {
    @MainActor
    func testOnlyRecentLinksAndLocalFilesEnterTheOpenRoutes() throws {
        for scheme in ["menrvamini", "menrvapocket"] {
            XCTAssertEqual(RootView.incomingURL(try XCTUnwrap(URL(string: "\(scheme)://Recent"))), .recent)
            for tail in ["unknown", "unknown/item.procraft", "unknown/item.procraft-plugin"] {
                XCTAssertNil(RootView.incomingURL(try XCTUnwrap(URL(string: "\(scheme)://\(tail)"))))
            }
        }
        XCTAssertNil(RootView.incomingURL(try XCTUnwrap(URL(string: "menrva://recent"))))
        XCTAssertEqual(RootView.incomingURL(URL(fileURLWithPath: "/tmp/Sketch.procraft")), .document)
        for suffix in [".craft-plugin", ".procraft-plugin", ".tooncraft-plugin", ".PROCRAFTPLUGIN"] {
            XCTAssertEqual(RootView.incomingURL(URL(fileURLWithPath: "/tmp/Brush" + suffix)), .plugin)
        }
    }

    func testGroupPDFShareDestinationKeepsSameNamedRequestsAndCollisionSeparate() throws {
        let exports = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: exports) }
        try FileManager.default.createDirectory(at: exports, withIntermediateDirectories: false)
        let occupied = UUID(), firstID = UUID(), secondID = UUID()
        let collision = exports.appendingPathComponent("group-pdf-" + occupied.uuidString)
        try FileManager.default.createDirectory(at: collision, withIntermediateDirectories: false)
        let sentinel = collision.appendingPathComponent("sentinel")
        try Data([9,8,7]).write(to: sentinel)
        var ids = [occupied, firstID].makeIterator()
        let first = try GalleryModel.groupPdfDestination(named: "Study.pdf", in: exports) { ids.next()! }
        let second = try GalleryModel.groupPdfDestination(named: "Study.pdf", in: exports) { secondID }
        try Data([1,2,3]).write(to: first)
        try Data([4,5,6]).write(to: second)
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(try Data(contentsOf: first), Data([1,2,3]))
        XCTAssertEqual(try Data(contentsOf: second), Data([4,5,6]))
        XCTAssertEqual(try Data(contentsOf: sentinel), Data([9,8,7]))
        XCTAssertThrowsError(try GalleryModel.groupPdfDestination(named: "Study.pdf", in: exports) { occupied })
        // Late cancel owns the actual published file, not its reused name.
        let old = try XCTUnwrap(GalleryModel.GroupPdfOwned(first))
        let moved = first.deletingLastPathComponent().appendingPathComponent("moved.pdf")
        try FileManager.default.moveItem(at: first, to: moved)
        try Data([6,5,4]).write(to: first)
        old.abandon()
        XCTAssertEqual(try Data(contentsOf: first), Data([6,5,4]))
        XCTAssertEqual(try Data(contentsOf: moved), Data([1,2,3]))
        let other = try XCTUnwrap(GalleryModel.GroupPdfOwned(second))
        other.abandon()
        XCTAssertFalse(FileManager.default.fileExists(atPath: second.path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: second.deletingLastPathComponent().path))
    }

    func testIndependentIdentityAndBothDocumentTypeNamespaces() throws {
        XCTAssertEqual(Bundle.main.bundleIdentifier, "hex.vncvltvred.menrva.mini")
        let info = try XCTUnwrap(Bundle.main.infoDictionary)
        let imported = try XCTUnwrap(info["UTImportedTypeDeclarations"] as? [[String: Any]])
        let docs = try XCTUnwrap(info["CFBundleDocumentTypes"] as? [[String: Any]])
        let declarations = Dictionary(uniqueKeysWithValues: try imported.map {
            (try XCTUnwrap($0["UTTypeIdentifier"] as? String), $0)
        })
        let handled = Set(docs.flatMap { $0["LSItemContentTypes"] as? [String] ?? [] })
        let suffixes = [
            "artwork": ["procraft"],
            "plugin": ["procraft-plugin", "procraftplugin"],
            "layered": ["procreate"],
            "brushes": ["brush", "brushset", "brushlibrary", "abr", "gbr", "gih", "vbr", "kpp", "sut", "sutg", "myb"],
            "palette": ["swatches", "aco", "ase"],
        ]
        for prefix in ["hex.vncvltvred.menrva.", "io.github.artcraftandroid.procraft."] {
            for (kind, extensions) in suffixes {
                let identifier = prefix + kind
                let declaration = try XCTUnwrap(declarations[identifier])
                let tags = try XCTUnwrap(declaration["UTTypeTagSpecification"] as? [String: Any])
                XCTAssertEqual(tags["public.filename-extension"] as? [String], extensions)
                XCTAssertTrue(handled.contains(identifier), identifier)
                let type = try XCTUnwrap(UTType(identifier))
                XCTAssertTrue(type.conforms(to: .data), identifier)
            }
        }
        XCTAssertEqual(info["UIDeviceFamily"] as? [Int], [1])
        XCTAssertTrue((info["UTExportedTypeDeclarations"] as? [[String: Any]] ?? []).isEmpty)
        XCTAssertEqual(galleryDragTypeIdentifiers(of: GalleryModel.nativePackageFormat), [
            "hex.vncvltvred.menrva.artwork", "io.github.artcraftandroid.procraft.artwork",
        ])
        XCTAssertEqual(galleryDragTypeIdentifiers(of: "PNG"), [UTType.png.identifier])
    }

    func testDualNativeDragRequestsCannotOverwriteOneAnother() throws {
        let fm = FileManager.default
        let exports = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: exports, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: exports) }
        let first = try GalleryModel.dragDestination(named: "Example.procraft", in: exports)
        let second = try GalleryModel.dragDestination(named: "Example.procraft", in: exports)
        XCTAssertNotEqual(first.deletingLastPathComponent(), second.deletingLastPathComponent())
        XCTAssertEqual(first.lastPathComponent, second.lastPathComponent)
        let a = Data([1, 2, 3])
        let b = Data([4, 5, 6])
        try a.write(to: first)
        try b.write(to: second)
        XCTAssertEqual(try Data(contentsOf: first), a)
        XCTAssertEqual(try Data(contentsOf: second), b)
    }
}
