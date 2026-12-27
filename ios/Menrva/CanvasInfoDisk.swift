import Foundation

/// A read-only bounded walk, cancelled when the particular Statistics page disappears.
/// Its only shared mutable field is protected by the lock.
final class CanvasInfoDiskRequest: @unchecked Sendable {
    let id = UUID()
    private let folder: String
    private let lock = NSLock()
    private var cancelled = false

    init(folder: String) {
        self.folder = folder
    }

    func cancel() {
        lock.lock()
        cancelled = true
        lock.unlock()
    }

    func accepts(owns: Bool) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return owns && !cancelled
    }

    private struct RootIdentity: Equatable {
        let device: UInt64
        let file: UInt64
    }

    /// An actual directory, not a terminal symbolic link; check the same native file
    /// identity before and after this metadata observation.
    private func identity(_ manager: FileManager) -> RootIdentity? {
        guard let attributes = try? manager.attributesOfItem(atPath: folder),
              attributes[.type] as? FileAttributeType == .typeDirectory,
              let device = attributes[.systemNumber] as? NSNumber,
              let file = attributes[.systemFileNumber] as? NSNumber else { return nil }
        return RootIdentity(device: device.uint64Value, file: file.uint64Value)
    }

    /// Preserve the platform's previous URL fileSize summation for actual project entries;
    /// never present a partial or overflowed total as if it were a complete measurement.
    func measure(entryLimit: Int = 1_000_000, depthLimit: Int = 64, active: () -> Bool = { true }) -> UInt64? {
        guard accepts(owns: active()), entryLimit > 0, depthLimit > 0 else { return nil }
        let manager = FileManager()
        guard let before = identity(manager) else { return nil }
        let root = URL(fileURLWithPath: folder, isDirectory: true)
        let keys: Set<URLResourceKey> = [.fileSizeKey, .isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey]
        var complete = true
        guard let walk = manager.enumerator(at: root, includingPropertiesForKeys: Array(keys), options: [], errorHandler: { _, _ in
            complete = false
            return false
        }) else { return nil }
        var entries = 1 // the root
        var total: UInt64 = 0
        for item in walk {
            guard accepts(owns: active()), entries < entryLimit, walk.level <= depthLimit,
                  let file = item as? URL, let values = try? file.resourceValues(forKeys: keys) else { return nil }
            entries += 1
            // The URL enumerator already does not descend through symlinks; do not count
            // their target or follow any user-created foreign reference.
            if values.isSymbolicLink == true {
                walk.skipDescendants()
                continue
            }
            guard walk.level < depthLimit || values.isDirectory != true else { return nil }
            if values.isRegularFile == true, values.fileSize == nil { return nil }
            if let size = values.fileSize {
                guard size >= 0 else { return nil }
                let (sum, overflowed) = total.addingReportingOverflow(UInt64(size))
                guard !overflowed else { return nil }
                total = sum
            }
        }
        guard complete, accepts(owns: active()), identity(manager) == before else { return nil }
        return total
    }

    /// Blocking directory IO belongs on a utility queue, not the main or cooperative executor.
    func measureOnWorker() async -> UInt64? {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(returning: self.measure())
            }
        }
    }
}

/// A fresh Statistics appearance owns its one asynchronous result.
struct CanvasInfoDiskState {
    private(set) var request: CanvasInfoDiskRequest?
    private(set) var bytes: UInt64?

    init() {}

    mutating func select(showing: Bool, folder: String) {
        guard showing != (request != nil) else { return }
        request?.cancel()
        request = showing ? CanvasInfoDiskRequest(folder: folder) : nil
        bytes = nil
    }

    @discardableResult
    mutating func publish(_ read: CanvasInfoDiskRequest, bytes measured: UInt64?, owns: Bool) -> Bool {
        guard request === read, read.accepts(owns: owns) else { return false }
        bytes = measured
        return true
    }
}
