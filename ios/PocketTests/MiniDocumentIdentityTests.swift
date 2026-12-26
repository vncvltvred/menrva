import Foundation
import UniformTypeIdentifiers
import XCTest
@testable import MenrvaMini

/// Hosted on the real Mini target: check its actual generated plist and registered types.
final class MiniDocumentIdentityTests: XCTestCase {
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
