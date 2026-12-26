#if MENRVA_POCKET
import Foundation
import Observation
import os
import UIKit

/// A residency target, not a document limit or a quality level. All profiles keep the same
/// resolution, logical layer limit, undo settings, brush data and renderer.
enum PocketLayerCacheProfile: String, CaseIterable {
    case conserve, balanced, responsive

    var title: String {
        switch self {
        case .conserve: tr("Conserve")
        case .balanced: tr("Balanced")
        case .responsive: tr("Responsive")
        }
    }

    private var divisor: UInt64 {
        switch self {
        case .conserve: 8
        case .balanced: 6
        case .responsive: 4
        }
    }

    private var maximumMiB: UInt64 {
        switch self {
        case .conserve: 256
        case .balanced: 512
        case .responsive: 768
        }
    }

    private var fallbackMiB: UInt64 {
        switch self {
        case .conserve: 96
        case .balanced: 128
        case .responsive: 192
        }
    }

    /// Process headroom is advisory, never a memory reservation or jetsam limit. Zero can mean
    /// the simulator or an unavailable/exhausted estimate: unlike the full iPad policy, never
    /// turn it into the core's sentinel for unlimited resident layer textures.
    func bytes(available: UInt64, physical: UInt64) -> UInt64 {
        let mib: UInt64 = 1 << 20
        let maximum = maximumMiB * mib
        let fallback = fallbackMiB * mib
        let requested = available > 0
            ? available / divisor
            : min(fallback, physical > 0 ? physical / 16 : fallback)
        let physicalLimit = physical > 0 ? physical / 4 : maximum
        return max(mib, min(requested, min(maximum, physicalLimit)))
    }
}

/// Only the phone target creates or reads this preference. A change takes effect on the next
/// launch, not by replacing resources under an open stroke or model. The adaptive opening guard
/// can only make a future allocation more conservative than this initial target.
@Observable
final class PocketResourcePolicy {
    static let shared = PocketResourcePolicy()
    static let preference = "pocketLayerCacheProfile"

    private(set) var selected: PocketLayerCacheProfile
    private(set) var installed: PocketLayerCacheProfile?
    private(set) var installedBytes: UInt64 = 0

    private init() {
        selected = UserDefaults.standard.string(forKey: Self.preference)
            .flatMap(PocketLayerCacheProfile.init(rawValue:)) ?? .balanced
    }

    var rowValue: String {
        installed == selected ? selected.title : tr("{0} (next launch)", selected.title)
    }

    func chooseNext() {
        let choices = PocketLayerCacheProfile.allCases
        let next = ((choices.firstIndex(of: selected) ?? 0) + 1) % choices.count
        selected = choices[next]
        UserDefaults.standard.set(selected.rawValue, forKey: Self.preference)
    }

    func installInitialBudget() {
        let available = UInt64(max(os_proc_available_memory(), 0))
        let physical = ProcessInfo.processInfo.physicalMemory
        let bytes = selected.bytes(available: available, physical: physical)
        setResidentBudget(bytes: bytes)
        setPocketOpeningBudget(enabled: true)
        installed = selected
        installedBytes = bytes
        AppLog.info("memory", "Pocket layer-cache profile \(selected.rawValue): \(bytes >> 20) MiB target; process headroom \(available >> 20) MiB (advisory, zero unknown)")
    }
}

/// UI-thread mailbox for recreatable-cache trims. At most one running and one latest pending
/// request; warning bursts do not hold a queue of old artwork sessions. The core's active
/// stroke/held canvas rules still own what is safe to shed. No wait or GPU work on the UI thread.
final class PocketTrimQueue {
    static let shared = PocketTrimQueue()
    private var busy = false
    private var pending = false
    private weak var latest: CanvasSession?

    #if DEBUG
    private(set) var completed = 0
    var idle: Bool { !busy && !pending }
    #endif

    private init() {}

    func request(session: CanvasSession?) {
        precondition(Thread.isMainThread)
        latest = session
        pending = true
        drain()
    }

    private func drain() {
        guard !busy && pending else { return }
        busy = true
        pending = false
        let session = latest
        latest = nil
        DispatchQueue.global(qos: .utility).async {
            if let session {
                session.trimMemory()
            } else {
                trimPocketGalleryCaches()
            }
            DispatchQueue.main.async {
                #if DEBUG
                self.completed += 1
                #endif
                self.busy = false
                self.drain()
            }
        }
    }
}
#endif
