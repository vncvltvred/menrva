import Foundation
import ImageIO
import PhotosUI
import UIKit
import UniformTypeIdentifiers

/// A second accepted request is not queued behind someone else's picker. A late or repeated
/// native callback cannot answer the same request twice; a transfer stays in charge until done.
struct PocketPluginRequestGate {
    private var token: UUID?
    private var transferring = false

    mutating func begin() -> UUID? {
        guard token == nil else { return nil }
        let new = UUID()
        token = new
        transferring = false
        return new
    }

    mutating func take(_ wanted: UUID) -> Bool {
        guard token == wanted, !transferring else { return false }
        transferring = true
        return true
    }

    mutating func finish(_ wanted: UUID) -> Bool {
        guard token == wanted, transferring else { return false }
        token = nil
        transferring = false
        return true
    }
}

/// File-backed transfers only. Files are copied in chunks, and a batch can't exceed 1GiB or
/// 64 items (the core's per-file and count limits; Pocket also caps the aggregate). A sampled
/// image is never made larger than its asked size or 4096 pixels on a side.
enum PocketPluginTransfer {
    static let mostBytes: UInt64 = 1 << 30
    static let mostFiles = 64
    static let mostImageSide: UInt32 = 4096

    static func canPick(_ pick: PluginPick) -> Bool {
        // Clipboard needs an explicit user-driven paste control; never read it silently.
        guard pick.from != .clipboard else { return false }
        return pick.mostSide.map { $0 >= 16 && $0 <= mostImageSide } ?? true
    }

    static func types(_ accept: [String]) -> [UTType] {
        var found: [UTType] = []
        for one in accept {
            let word = one.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            let type: UTType?
            switch word {
            case "*/*": return [.data]
            case "image/*": type = .image
            case "audio/*": type = .audio
            case "video/*": type = .movie
            case "text/*": type = .text
            default:
                type = word.hasPrefix(".") ? UTType(filenameExtension: String(word.dropFirst())) : UTType(mimeType: word)
            }
            if let type, !found.contains(type) { found.append(type) }
        }
        // The chooser still asks the person, even if no type is recognised by the OS.
        return found.isEmpty ? [.data] : found
    }

    static func scratch() throws -> URL {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("pocket-plugin-transfers", isDirectory: true)
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    /// Exact streaming copy of a regular file. A partial or oversized copy is removed.
    static func copyBounded(from source: URL, to target: URL, limit: UInt64) throws -> UInt64 {
        let files = FileManager.default
        let attrs = try source.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
        guard attrs.isRegularFile == true, attrs.isSymbolicLink != true,
              attrs.fileSize.map({ UInt64(max(0, $0)) <= limit }) ?? true,
              !files.fileExists(atPath: target.path), files.createFile(atPath: target.path, contents: nil) else {
            throw CocoaError(.fileReadUnknown)
        }
        var complete = false
        defer { if !complete { try? files.removeItem(at: target) } }
        let input = try FileHandle(forReadingFrom: source)
        defer { try? input.close() }
        let output = try FileHandle(forWritingTo: target)
        defer { try? output.close() }
        var total: UInt64 = 0
        while let bytes = try input.read(upToCount: 64 * 1024), !bytes.isEmpty {
            guard UInt64(bytes.count) <= limit - total else { throw CocoaError(.fileWriteOutOfSpace) }
            try output.write(contentsOf: bytes)
            total += UInt64(bytes.count)
        }
        try output.synchronize()
        complete = true
        return total
    }

    static func name(_ suggested: String?, of url: URL) -> String {
        let clean = suggested?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if SystemFolders.plainName(clean), !clean.contains("\\") { return clean }
        let fallback = url.lastPathComponent
        return SystemFolders.plainName(fallback) && !fallback.contains("\\") ? fallback : "file"
    }

    /// A picked file is the only input. Its original dimensions are supplied for a sampled
    /// picture (upright after EXIF orientation), like Android's bridge.
    static func handed(_ source: URL, name: String, to target: URL, most: UInt32?, limit: UInt64) throws -> (PickedFile, UInt64) {
        if let most {
            guard most >= 16, most <= mostImageSide else { throw CocoaError(.fileReadUnknown) }
            let attrs = try source.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
            guard attrs.isRegularFile == true, attrs.isSymbolicLink != true,
                  attrs.fileSize.map({ $0 >= 0 && UInt64($0) <= mostBytes }) ?? false else {
                throw CocoaError(.fileReadUnknown)
            }
            let noCache = [kCGImageSourceShouldCache: false] as CFDictionary
            if let image = CGImageSourceCreateWithURL(source as CFURL, noCache) {
                guard let metadata = CGImageSourceCopyPropertiesAtIndex(image, 0, noCache) as? [CFString: Any],
                      let width = (metadata[kCGImagePropertyPixelWidth] as? NSNumber)?.uint32Value,
                      let height = (metadata[kCGImagePropertyPixelHeight] as? NSNumber)?.uint32Value,
                      width > 0, height > 0, UInt64(width) * UInt64(height) <= 120_000_000 else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                let orientation = (metadata[kCGImagePropertyOrientation] as? NSNumber)?.intValue ?? 1
                let readable: Set<String> = ["public.png", "public.jpeg", "org.webmproject.webp", "com.compuserve.gif", "com.microsoft.bmp"]
                let kind = CGImageSourceGetType(image).map { $0 as String } ?? ""
                if max(width, height) > most || orientation != 1 || !readable.contains(kind) {
                    let options: [CFString: Any] = [
                        kCGImageSourceCreateThumbnailFromImageAlways: true,
                        kCGImageSourceCreateThumbnailWithTransform: true,
                        kCGImageSourceShouldCacheImmediately: true,
                        kCGImageSourceThumbnailMaxPixelSize: Int(most),
                    ]
                    guard let thumb = CGImageSourceCreateThumbnailAtIndex(image, 0, options as CFDictionary),
                          thumb.width > 0, thumb.height > 0, max(thumb.width, thumb.height) <= Int(most),
                          let space = CGColorSpace(name: CGColorSpace.sRGB),
                          let context = CGContext(data: nil, width: thumb.width, height: thumb.height,
                                                  bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
                        throw CocoaError(.fileReadCorruptFile)
                    }
                    context.draw(thumb, in: CGRect(x: 0, y: 0, width: CGFloat(thumb.width), height: CGFloat(thumb.height)))
                    guard let converted = context.makeImage(),
                          let dest = CGImageDestinationCreateWithURL(target as CFURL, UTType.png.identifier as CFString, 1, nil) else {
                        throw CocoaError(.fileWriteUnknown)
                    }
                    CGImageDestinationAddImage(dest, converted, nil)
                    guard CGImageDestinationFinalize(dest),
                          let bytes = try target.resourceValues(forKeys: [.fileSizeKey]).fileSize,
                          bytes >= 0, UInt64(bytes) <= limit else {
                        try? FileManager.default.removeItem(at: target)
                        throw CocoaError(.fileWriteOutOfSpace)
                    }
                    let swap = (5...8).contains(orientation)
                    return (PickedFile(name: name, path: target.path, width: swap ? height : width, height: swap ? width : height), UInt64(bytes))
                }
            } else if UTType(filenameExtension: source.pathExtension)?.conforms(to: .image) == true {
                // The request promised a bounded image; never hand an undecodable image as a
                // large original just because downsampling failed.
                throw CocoaError(.fileReadCorruptFile)
            }
        }
        let bytes = try copyBounded(from: source, to: target, limit: limit)
        return (PickedFile(name: name, path: target.path, width: 0, height: 0), bytes)
    }

    /// The Rust API already validates its path and name. Verify the export still resolves inside
    /// this plugin's own data directory before making a snapshot for a user-selected save.
    static func ownedExport(plugin: String, path: String, name: String, support: URL) -> URL? {
        guard SystemFolders.plainName(plugin), !plugin.contains("\\"),
              SystemFolders.plainName(name), !name.hasPrefix("."), !name.contains("\\") else { return nil }
        let expected = support.appendingPathComponent("plugins", isDirectory: true).standardizedFileURL.resolvingSymlinksInPath()
        let own = expected.appendingPathComponent(plugin, isDirectory: true).appendingPathComponent("data", isDirectory: true)
            .standardizedFileURL
        let root = own.resolvingSymlinksInPath()
        let source = URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath()
        // Even a sibling plugin's directory is not a valid redirected data root.
        guard root.path == own.path, source.path.hasPrefix(root.path + "/") else { return nil }
        return source
    }
}

/// Pocket invokes the existing core's callback contract. System pickers remain user-mediated.
/// The ordinary iPad implementation and its consent flow are untouched.
@MainActor
final class PocketPluginFileActions {
    static let shared = PocketPluginFileActions()
    private var gate = PocketPluginRequestGate()
    private var photoDelegate: PocketPluginPhotoDelegate?

    private var store: Plugins { PluginsModel.shared.store }

    private func begin() -> UUID? {
        guard UIApplication.shared.applicationState == .active, !FilePicker.isShowing else { return nil }
        return gate.begin()
    }

    func folder(plugin: String, request: UInt64) {
        guard let token = begin(), gate.take(token) else {
            store.folderPicked(plugin: plugin, request: request, location: nil, name: "")
            return
        }
        PluginsModel.shared.askFolder(plugin: plugin, request: request) { [weak self] in
            _ = self?.gate.finish(token)
        }
    }

    func pick(plugin: String, request: UInt64, pick: PluginPick) {
        let store = self.store
        guard PocketPluginTransfer.canPick(pick), let token = begin() else {
            store.filesPicked(plugin: plugin, request: request, files: [])
            return
        }
        switch pick.from {
        case .files:
            FilePicker.present(types: PocketPluginTransfer.types(pick.accept), multiple: pick.many, copies: true, onPicked: { urls in
                self.takeFiles(token, plugin: plugin, request: request, pick: pick, urls: urls)
            }, onCancelled: {
                self.takeFiles(token, plugin: plugin, request: request, pick: pick, urls: [])
            })
        case .photos:
            showPhotos(token, plugin: plugin, request: request, pick: pick)
        case .clipboard:
            // canPick refuses it before dispatch; keep a complete cancellation path nonetheless.
            takeFiles(token, plugin: plugin, request: request, pick: pick, urls: [])
        }
    }

    private func takeFiles(_ token: UUID, plugin: String, request: UInt64, pick: PluginPick, urls: [URL]) {
        guard gate.take(token) else { return }
        let store = self.store
        DispatchQueue.global(qos: .utility).async {
            var handed: [PickedFile] = []
            if !urls.isEmpty, let dir = try? PocketPluginTransfer.scratch() {
                defer { try? FileManager.default.removeItem(at: dir) }
                var remaining = PocketPluginTransfer.mostBytes
                for (i, url) in urls.prefix(pick.many ? PocketPluginTransfer.mostFiles : 1).enumerated() {
                    let target = dir.appendingPathComponent(String(i))
                    let name = PocketPluginTransfer.name(nil, of: url)
                    if let (file, bytes) = try? PocketPluginTransfer.handed(url, name: name, to: target,
                                                                          most: pick.mostSide, limit: remaining) {
                        handed.append(file)
                        remaining -= bytes
                    }
                }
                // The core makes its own copies synchronously before the staging directory goes.
                store.filesPicked(plugin: plugin, request: request, files: handed)
            } else {
                store.filesPicked(plugin: plugin, request: request, files: [])
            }
            DispatchQueue.main.async { _ = self.gate.finish(token) }
        }
    }

    private func showPhotos(_ token: UUID, plugin: String, request: UInt64, pick: PluginPick) {
        guard let top = FilePicker.topController(), !top.isBeingPresented, !top.isBeingDismissed else {
            takeFiles(token, plugin: plugin, request: request, pick: pick, urls: [])
            return
        }
        var config = PHPickerConfiguration()
        config.filter = .images
        config.selectionLimit = pick.many ? PocketPluginTransfer.mostFiles : 1
        config.preferredAssetRepresentationMode = .current
        let controller = PHPickerViewController(configuration: config)
        let delegate = PocketPluginPhotoDelegate { results in
            self.photoDelegate = nil
            self.takePhotos(token, plugin: plugin, request: request, pick: pick, results: results)
        }
        photoDelegate = delegate
        controller.delegate = delegate
        top.present(controller, animated: true)
        controller.presentationController?.delegate = delegate
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak controller, weak delegate] in
            if controller?.presentingViewController == nil { delegate?.finish([]) }
        }
    }

    private func takePhotos(_ token: UUID, plugin: String, request: UInt64, pick: PluginPick, results: [PHPickerResult]) {
        guard gate.take(token) else { return }
        let store = self.store
        // Each NSItemProvider's temporary file is only promised during that callback. Convert
        // or copy it there, sequentially, rather than materialize all photos as Data/UIImages.
        Task { @MainActor in
            var handed: [PickedFile] = []
            if !results.isEmpty, let dir = try? PocketPluginTransfer.scratch() {
                defer { try? FileManager.default.removeItem(at: dir) }
                var remaining = PocketPluginTransfer.mostBytes
                let accepted = PocketPluginTransfer.types(pick.accept)
                for (i, result) in results.prefix(pick.many ? PocketPluginTransfer.mostFiles : 1).enumerated() {
                    let provider = result.itemProvider
                    guard let type = provider.registeredTypeIdentifiers.first(where: { key in
                        guard let type = UTType(key), type.conforms(to: .image) else { return false }
                        return accepted.contains(.data) || accepted.contains(where: { type.conforms(to: $0) })
                    }) else { continue }
                    let target = dir.appendingPathComponent(String(i))
                    let suggested = provider.suggestedName
                    let limit = remaining
                    let hand: (PickedFile, UInt64)? = await withCheckedContinuation { resume in
                        provider.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
                            guard let url else { resume.resume(returning: nil); return }
                            let name = PocketPluginTransfer.name(suggested, of: url)
                            resume.resume(returning: try? PocketPluginTransfer.handed(url, name: name, to: target,
                                                                                    most: pick.mostSide, limit: limit))
                        }
                    }
                    if let (file, bytes) = hand {
                        handed.append(file)
                        remaining -= bytes
                    }
                }
                await Self.tellPicked(store, plugin: plugin, request: request, files: handed)
            } else {
                await Self.tellPicked(store, plugin: plugin, request: request, files: [])
            }
            _ = gate.finish(token)
        }
    }

    /// Core copies can be expensive; do not perform them on the main actor.
    private nonisolated static func tellPicked(_ store: Plugins, plugin: String, request: UInt64, files: [PickedFile]) async {
        await withCheckedContinuation { resume in
            DispatchQueue.global(qos: .utility).async {
                store.filesPicked(plugin: plugin, request: request, files: files)
                resume.resume()
            }
        }
    }

    func save(plugin: String, request: UInt64, path: String, name: String) {
        let store = self.store
        guard let token = begin() else {
            store.fileSaved(plugin: plugin, request: request, saved: false)
            return
        }
        DispatchQueue.global(qos: .utility).async {
            let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? URL(fileURLWithPath: NSTemporaryDirectory())
            guard let source = PocketPluginTransfer.ownedExport(plugin: plugin, path: path, name: name, support: support),
                  let dir = try? PocketPluginTransfer.scratch() else {
                DispatchQueue.main.async { self.finishSave(token, plugin: plugin, request: request, dir: nil, saved: false) }
                return
            }
            let snapshot = dir.appendingPathComponent(name)
            guard (try? PocketPluginTransfer.copyBounded(from: source, to: snapshot, limit: PocketPluginTransfer.mostBytes)) != nil else {
                DispatchQueue.main.async { self.finishSave(token, plugin: plugin, request: request, dir: dir, saved: false) }
                return
            }
            DispatchQueue.main.async {
                guard UIApplication.shared.applicationState == .active else {
                    self.finishSave(token, plugin: plugin, request: request, dir: dir, saved: false)
                    return
                }
                FilePicker.presentExport(snapshot) { saved in
                    self.finishSave(token, plugin: plugin, request: request, dir: dir, saved: saved)
                }
            }
        }
    }

    private func finishSave(_ token: UUID, plugin: String, request: UInt64, dir: URL?, saved: Bool) {
        guard gate.take(token) else { return }
        let store = self.store
        DispatchQueue.global(qos: .utility).async {
            if let dir { try? FileManager.default.removeItem(at: dir) }
            store.fileSaved(plugin: plugin, request: request, saved: saved)
            DispatchQueue.main.async { _ = self.gate.finish(token) }
        }
    }
}

/// The system's own selected-photo picker, not library-wide permission. A dismissal or a picker
/// that never presented answers once with no files.
@MainActor
private final class PocketPluginPhotoDelegate: NSObject, PHPickerViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
    private var done: (([PHPickerResult]) -> Void)?

    init(done: @escaping ([PHPickerResult]) -> Void) { self.done = done }

    func finish(_ results: [PHPickerResult]) {
        let answer = done
        done = nil
        answer?(results)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        finish(results)
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { finish([]) }
}
