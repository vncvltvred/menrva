import Foundation

/// Main-thread ownership of the autosave, graphics and material recovery poll. Revoking its watch
/// does not pretend that a native call stops. The occupied slot is returned by that exact read.
final class CanvasRecoveryWatchOwner {
    final class Watch {
        fileprivate let session: ObjectIdentifier

        fileprivate init(session: AnyObject) {
            self.session = ObjectIdentifier(session)
        }
    }

    final class Read {
        fileprivate let watch: Watch

        fileprivate init(watch: Watch) {
            self.watch = watch
        }
    }

    struct Reading {
        let reopened: UInt64
        let saveFailure: String?
        let failure: String?
        let material: MaterialRecoveryNotice?

        /// One native worker takes each independent notice once, off Main. Read the cumulative
        /// recovery counter after the other calls in case one waited through a graphics restart.
        static func read(_ session: CanvasSession) -> Reading {
            let reason = session.takeSaveFailure()
            let failure = session.takeFailure()
            let material = session.takeMaterialRecoveryNotice()
            return Reading(reopened: session.reopenedAfterLoss(), saveFailure: reason, failure: failure, material: material)
        }
    }

    struct Receipt {
        /// Only a genuinely increased counter requires the UI to refresh recovered layers.
        let reopened: UInt64?
        /// Warnings are independent of whether the counter has increased.
        let reading: Reading
    }

    private var current: Watch?
    private var active: Read?
    private weak var seenSession: AnyObject?
    private var reopenedSeen: UInt64 = 0

    func begin(session: AnyObject) -> Watch {
        if seenSession !== session {
            seenSession = session
            reopenedSeen = 0
        }
        let watch = Watch(session: session)
        current = watch
        return watch
    }

    func revoke() {
        current = nil
    }

    func owns(_ watch: Watch, session: AnyObject) -> Bool {
        current === watch && watch.session == ObjectIdentifier(session) && seenSession === session
    }

    func take(_ watch: Watch, session: AnyObject) -> Read? {
        guard active == nil, owns(watch, session: session) else { return nil }
        let read = Read(watch: watch)
        active = read
        return read
    }

    /// Always releases its own slot, even after a close or a quiet read. An old callback can
    /// neither publish into a new watch nor release a later read. The live recovery count is
    /// a cheap atomic native read, made only for the exact current session.
    func finish(_ read: Read, session: AnyObject, reading: Reading, currentRecovery: () -> UInt64) -> Receipt? {
        guard active === read else { return nil }
        active = nil
        guard owns(read.watch, session: session) else { return nil }
        let count = max(reading.reopened, currentRecovery())
        let advanced: UInt64? = count > reopenedSeen ? count : nil
        if let advanced { reopenedSeen = advanced }
        return Receipt(reopened: advanced, reading: reading)
    }
}
