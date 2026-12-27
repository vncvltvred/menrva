import Foundation

/// Main-thread owner for ordinary model layer rows in one part/channel visit.
final class ActiveModelThumbnailOwner {
    final class Visit {
        let session: AnyObject
        let part: Int
        let channel: Int

        init(session: AnyObject, part: Int, channel: Int) {
            self.session = session
            self.part = part
            self.channel = channel
        }
    }

    final class Batch {
        let visit: Visit
        fileprivate let order: UInt64

        fileprivate init(visit: Visit, order: UInt64) {
            self.visit = visit
            self.order = order
        }
    }

    final class Request {
        let visit: Visit
        let layer: UInt64
        fileprivate let order: UInt64

        fileprivate init(visit: Visit, layer: UInt64, order: UInt64) {
            self.visit = visit
            self.layer = layer
            self.order = order
        }
    }

    private var currentVisit: Visit?
    private var currentBatch: Batch?
    private var order: UInt64 = 0
    private var latest: [UInt64: Request] = [:]

    private func visit(session: AnyObject, part: Int, channel: Int) -> Visit {
        if let currentVisit, currentVisit.session === session, currentVisit.part == part, currentVisit.channel == channel {
            return currentVisit
        }
        revoke()
        let visit = Visit(session: session, part: part, channel: channel)
        currentVisit = visit
        return visit
    }

    func revoke() {
        currentVisit = nil
        currentBatch = nil
        latest.removeAll()
    }

    func retain(_ live: Set<UInt64>) {
        if latest.keys.contains(where: { !live.contains($0) }) {
            latest = latest.filter { live.contains($0.key) }
        }
    }

    func batch(session: AnyObject, part: Int, channel: Int) -> Batch {
        order += 1
        let batch = Batch(visit: visit(session: session, part: part, channel: channel), order: order)
        currentBatch = batch
        return batch
    }

    func read(_ batch: Batch, layer: UInt64) -> Request? {
        guard currentBatch === batch, currentVisit === batch.visit else { return nil }
        // A later read of the same row owns it, even if an earlier batch only just reached it.
        if let previous = latest[layer], previous.order >= batch.order { return nil }
        let request = Request(visit: batch.visit, layer: layer, order: batch.order)
        latest[layer] = request
        return request
    }

    private func matches(_ visit: Visit, session: AnyObject, part: Int, channel: Int) -> Bool {
        currentVisit === visit && visit.session === session && visit.part == part && visit.channel == channel
    }

    func accepts(_ batch: Batch, session: AnyObject, part: Int, channel: Int) -> Bool {
        currentBatch === batch && matches(batch.visit, session: session, part: part, channel: channel)
    }

    func accepts(_ request: Request, session: AnyObject, part: Int, channel: Int) -> Bool {
        latest[request.layer] === request && matches(request.visit, session: session, part: part, channel: channel)
    }
}
