import Foundation
import UIKit

/// An ArtworkStore returns the full artwork folder, including its source root and any stack.
/// A timestamp alone cannot identify a card: reordering a stack changes the lead without
/// changing the lead artworks' timestamps or the gallery's save generation.
struct GalleryThumbnailKey: Hashable, Sendable {
    let artworkDir: String
    let modifiedMs: Int64
    let savedVersion: Int

    var filePath: String {
        (artworkDir as NSString).appendingPathComponent("thumbnail.png")
    }
}

struct GalleryThumbnailRequest: Equatable {
    let key: GalleryThumbnailKey
    fileprivate let generation: UInt64
}

/// The view owns the one current decode request and its last accepted image. The generation
/// also distinguishes A→B→A while an older detached A read is still completing.
struct GalleryThumbnailState<Picture> {
    private var generation: UInt64 = 0
    private var pending: GalleryThumbnailRequest?
    private var loaded: (key: GalleryThumbnailKey, picture: Picture?)?

    mutating func begin(_ key: GalleryThumbnailKey) -> GalleryThumbnailRequest {
        generation &+= 1
        let request = GalleryThumbnailRequest(key: key, generation: generation)
        pending = request
        return request
    }

    @discardableResult
    mutating func finish(_ request: GalleryThumbnailRequest, picture: Picture?, cancelled: Bool) -> Bool {
        guard pending == request else { return false }
        pending = nil
        guard !cancelled else { return false }
        loaded = (request.key, picture)
        return true
    }

    /// Never display another artwork, even for the single frame before the new task starts.
    /// For the *same* artwork, preserve the prior accepted thumbnail until its freshly
    /// requested timestamp/save generation has been decoded (as the gallery did before).
    func displayed(for key: GalleryThumbnailKey) -> Picture? {
        guard let loaded, loaded.key.artworkDir == key.artworkDir else { return nil }
        return loaded.picture
    }
}

/// Read the real thumbnail at the captured source path, off the main actor. Cancellation of
/// the view's task cannot cancel UIImage's synchronous read; the owner must refuse its result.
func readGalleryThumbnail(_ key: GalleryThumbnailKey) async -> UIImage? {
    let path = key.filePath
    return await Task.detached(priority: .userInitiated) { UIImage(contentsOfFile: path) }.value
}
