import Foundation
import UIKit

/// The two live native render routes. Imported pictures and faces are not live preview requests.
enum ReferencePreviewSource: Equatable {
    case canvas, model
}

/// The last accepted image and its real source. Only one frame per pane is retained; it must never
/// be interpreted as a picture of the other route while that route's first read is pending.
struct ReferencePreviewFrame {
    let source: ReferencePreviewSource
    let image: UIImage
    let whole: Bool
    let side: UInt32

    func picture(for source: ReferencePreviewSource?) -> UIImage? {
        source == self.source ? image : nil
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
