import Foundation

/// Main-thread ownership of mesh-row reads. Each catalog visit is an actual session and immutable
/// ordered mesh catalog at its native recovery count, even if the next catalog looks identical.
final class SubmeshThumbnailOwner<Value> {
    final class Visit {
        let session: CanvasSession
        let rows: [SubmeshInfo]
        let recovery: UInt64

        fileprivate init(session: CanvasSession, rows: [SubmeshInfo], recovery: UInt64) {
            self.session = session
            self.rows = rows
            self.recovery = recovery
        }
    }

    fileprivate final class Request {
        let visit: Visit
        var next = 0
        var pictures: [Int: Value] = [:]

        init(visit: Visit) {
            self.visit = visit
        }
    }

    final class Read {
        fileprivate let request: Request
        let index: Int

        var visit: Visit { request.visit }

        fileprivate init(request: Request, index: Int) {
            self.request = request
            self.index = index
        }
    }

    private var currentVisit: Visit?
    private var latest: Request?
    private var active: Read?

    func beginVisit(session: CanvasSession, rows: [SubmeshInfo], recovery: UInt64) -> Visit {
        revoke()
        let visit = Visit(session: session, rows: rows, recovery: recovery)
        currentVisit = visit
        return visit
    }

    /// Retire pending work and collected pictures, but not the slot of a native read in flight.
    func revoke() {
        latest?.pictures.removeAll()
        latest = nil
        currentVisit = nil
    }

    @discardableResult
    func offer(_ visit: Visit) -> Bool {
        guard currentVisit === visit, !visit.rows.isEmpty else { return false }
        latest?.pictures.removeAll()
        latest = Request(visit: visit)
        return true
    }

    func take(visit: Visit, session: CanvasSession, recovery: UInt64) -> Read? {
        guard active == nil, currentVisit === visit, visit.session === session, visit.recovery == recovery,
              let request = latest, request.visit === visit, request.next < visit.rows.count else { return nil }
        let read = Read(request: request, index: request.next)
        active = read
        return read
    }

    /// Finish exactly this row's occupied slot. The established iOS whole-batch publication is
    /// retained: only the completed current batch may merge its successful images into the UI.
    /// An old completion neither publishes nor releases a newer read's slot.
    func finish(_ read: Read, image: Value?, visit: Visit?, session: CanvasSession?, recovery: UInt64?) -> [Int: Value]? {
        guard active === read else { return nil }
        active = nil
        let request = read.request
        guard latest === request else { return nil }
        guard currentVisit === visit, request.visit === visit, request.visit.session === session,
              request.visit.recovery == recovery else {
            latest = nil
            return nil
        }
        if let image { request.pictures[read.index] = image }
        request.next = read.index + 1
        guard request.next == request.visit.rows.count else { return nil }
        latest = nil
        return request.pictures
    }
}
