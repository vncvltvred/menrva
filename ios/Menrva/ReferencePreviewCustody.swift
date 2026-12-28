import Foundation
import UIKit

/// The two live native render routes. Imported pictures and faces are not live preview requests.
enum ReferencePreviewSource: Equatable {
    case canvas, model
}

/// The last accepted image belongs to its exact native request, not just its source label. A
/// later visit to the same source cannot display or sample it before that visit's own read.
struct ReferencePreviewFrame {
    fileprivate let request: ReferencePreviewReadOwner.Request
    let image: UIImage
    let whole: Bool
    let side: UInt32

    var source: ReferencePreviewSource {
        request.source
    }
}

/// Main-thread read custody. A visit changes when the pane switches mode or visibility. The
/// in-flight read still owns its slot until its cooldown ends, even after its result is retired.
struct ReferencePreviewReadOwner {
    struct Request: Equatable {
        fileprivate let id: UUID
        fileprivate let visit: UUID
        fileprivate let session: ObjectIdentifier
        let source: ReferencePreviewSource
    }

    private(set) var visit = UUID()
    private var active: Request?
    private var pending = false

    mutating func revokeVisit() {
        visit = UUID()
        pending = false
    }

    mutating func begin(session: AnyObject, source: ReferencePreviewSource) -> Request? {
        guard active == nil else {
            pending = true
            return nil
        }
        let request = Request(id: UUID(), visit: visit, session: ObjectIdentifier(session), source: source)
        active = request
        return request
    }

    /// `currentSource` is nil if the actual pane/session is no longer retained, shown or readable.
    func accepts(_ request: Request, session: AnyObject, currentSource: ReferencePreviewSource?) -> Bool {
        active == request && request.visit == visit && request.session == ObjectIdentifier(session) &&
            currentSource == request.source
    }

    /// Accept an image only while its actual worker still owns the slot and visit.
    func frame(
        _ request: Request, session: AnyObject, currentSource: ReferencePreviewSource?,
        image: UIImage, whole: Bool, side: UInt32
    ) -> ReferencePreviewFrame? {
        guard accepts(request, session: session, currentSource: currentSource) else { return nil }
        return ReferencePreviewFrame(request: request, image: image, whole: whole, side: side)
    }

    /// An already accepted image remains usable across ordinary refreshes of the same visit,
    /// including after its worker completed, but not after a source, visibility or session change.
    func owns(_ frame: ReferencePreviewFrame, session: AnyObject, currentSource: ReferencePreviewSource?) -> Bool {
        frame.request.visit == visit && frame.request.session == ObjectIdentifier(session) &&
            currentSource == frame.source
    }

    /// Release precisely this completed worker's slot. Repeated changes coalesce into one fresh
    /// request, and an old callback cannot release or schedule work for a newer in-flight request.
    mutating func finish(_ request: Request, canRead: Bool) -> Bool {
        guard active == request else { return false }
        active = nil
        let again = pending && canRead
        pending = false
        return again
    }
}
