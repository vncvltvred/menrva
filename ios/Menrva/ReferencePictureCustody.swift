import Foundation

/// Main-thread request ownership. A pending selection is not an accepted picture; only a native
/// commit or explicit Clear changes the visible/storage revision that a restoration may show.
struct ReferencePictureCustody {
    private var pending: UUID?
    private(set) var revision = UUID()

    mutating func begin() -> UUID {
        let request = UUID()
        pending = request
        return request
    }

    func owns(_ request: UUID) -> Bool {
        pending == request
    }

    mutating func cancel() {
        pending = nil
    }

    @discardableResult
    mutating func finish(_ request: UUID, accepted: Bool) -> Bool {
        guard owns(request) else { return false }
        pending = nil
        if accepted { revision = UUID() }
        return true
    }

    mutating func clear() {
        cancel()
        revision = UUID()
    }

    /// A retained pane may now have a different index. A restoration follows only its accepted
    /// picture revision and the native receipt checked at its current, still-owned index.
    func acceptsRestoration(_ restoredRevision: UUID, stillOwned: () -> Bool) -> Bool {
        revision == restoredRevision && stillOwned()
    }
}
