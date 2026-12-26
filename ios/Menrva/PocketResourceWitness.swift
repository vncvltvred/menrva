#if DEBUG && MENRVA_POCKET && targetEnvironment(simulator)
// i18n: literal file (debug simulator witness diagnostics, not app UI)
import CryptoKit
import Foundation
import UIKit

/// Explicit debug launch argument only. This is a real Swift/UniFFI/Metal session with saved
/// artwork, parked textures, byte-level comparisons and a UIKit notification; not a simulation
/// of the renderer or a claim about hardware jetsam limits. All artwork is synthetic in tmp.
enum PocketResourceWitness {
    private static var started = false
    private static let side: UInt32 = 1536
    private static let count = 12

    private struct Failed: Error {
        let why: String
    }

    private static func require(_ condition: @autoclosure () -> Bool, _ why: String) throws {
        if !condition() { throw Failed(why: why) }
    }

    /// UserDefaults parsing and all arithmetic stay bounded, including zero estimates.
    private static func checkProfiles() throws {
        let mib: UInt64 = 1 << 20
        let gib = mib << 10
        try require(PocketLayerCacheProfile.conserve.bytes(available: 0, physical: 4*gib) == 96*mib, "Conserve unknown")
        try require(PocketLayerCacheProfile.balanced.bytes(available: 0, physical: 4*gib) == 128*mib, "Balanced unknown")
        try require(PocketLayerCacheProfile.responsive.bytes(available: 0, physical: 4*gib) == 192*mib, "Responsive unknown")
        try require(PocketLayerCacheProfile.balanced.bytes(available: 3*gib, physical: 8*gib) == 512*mib, "Balanced cap")
        try require(PocketLayerCacheProfile.responsive.bytes(available: .max, physical: .max) == 768*mib, "Responsive cap")
        try require(PocketLayerCacheProfile.conserve.bytes(available: 1, physical: 1) == mib, "Nonzero sentinel guard")
        try require(PocketLayerCacheProfile.balanced.bytes(available: 0, physical: 0) == 128*mib, "Missing estimates")
        for physical in [3*gib, 4*gib, 8*gib, 16*gib] {
            for available in [UInt64(0), 256*mib, gib, 2*gib, 6*gib] {
                let values = PocketLayerCacheProfile.allCases.map { $0.bytes(available: available, physical: physical) }
                try require(values[0] <= values[1] && values[1] <= values[2], "Ordered policy")
                try require(values.allSatisfy { $0 > 0 && $0 <= 768*mib }, "Bounded policy")
            }
        }
    }

    private static func hash(_ session: CanvasSession, _ id: UInt64, color: [UInt8]? = nil) throws -> [UInt8] {
        guard let picture = session.copyLayerContents(id: id) else { throw Failed(why: "Missing layer \(id)") }
        let bytes = Data(picture.rgba)
        try require(picture.width == side && picture.height == side && bytes.count == Int(side*side*4),
                    "Full resolution \(id)")
        if let color {
            try require(Array(bytes.prefix(4)) == color && Array(bytes.suffix(4)) == color, "Color \(id)")
        }
        return Array(SHA256.hash(data: bytes))
    }

    private static func compare(_ session: CanvasSession, _ digests: [UInt64: [UInt8]], _ limit: UInt32) throws {
        let stats = session.layerStats()
        try require(stats.used == UInt32(count) && stats.maximum == limit, "Logical layer count/limit")
        for (id, expected) in digests {
            let actual = try hash(session, id)
            try require(actual == expected, "Pixel mismatch \(id)")
        }
    }

    private static func nativeWork(restoreBudget: UInt64) throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("menrva-pocket-witness-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let dir = folder.appendingPathComponent("art").path
        // Same finite fallback as the smallest profile on a four-GiB phone. This exercises real
        // parking even on a simulator host with lots of RAM. Never persist this override.
        setResidentBudget(bytes: PocketLayerCacheProfile.conserve.bytes(available: 0, physical: 4 << 30))
        defer { setResidentBudget(bytes: restoreBudget) }
        var expected = [UInt64: [UInt8]]()
        var first: UInt64 = 0
        let logicalLimit = layersFor(width: side, height: side)
        try require(logicalLimit >= UInt32(count), "Layer capacity")
        do {
            let session = CanvasSession(width: side, height: side)
            defer { session.releaseCanvas() }
            try require(session.drawWithoutWindow(), "Initial native Metal canvas")
            for i in 0..<count {
                let id = i == 0 ? (session.layers().first(where: { $0.current })?.id ?? 0) : session.addLayer()
                try require(id != 0, "Layer creation")
                if i == 0 { first = id }
                let c = [UInt8(17+13*i), UInt8(239-11*i), UInt8(9+7*i), UInt8(255)]
                session.setColor(r: Float(c[0])/255, g: Float(c[1])/255, b: Float(c[2])/255)
                try require(session.fillLayer(id: id), "Painting fill")
                expected[id] = try hash(session, id, color: c)
            }
            try compare(session, expected, logicalLimit)
            try session.save(dir: dir)
        }
        // Actual saved-artwork open, not simply a newly created GPU texture. The core's canvas
        // made log must identify 12 layers and a nonzero number kept compressed.
        do {
            let session = try CanvasSession.open(dir: dir)
            defer { session.releaseCanvas() }
            try require(session.drawWithoutWindow(), "Parked artwork opens")
            try compare(session, expected, logicalLimit)
            for _ in 0..<8 {
                session.setShown(shown: false)
                session.trimMemory()
                session.setShown(shown: true)
            }
            try compare(session, expected, logicalLimit)
            let before = expected[first]
            _ = session.selectLayer(id: first)
            session.setColor(r: 1, g: 0, b: 1)
            try require(session.fillLayer(id: first), "Fill parked layer")
            let after = try hash(session, first, color: [255, 0, 255, 255])
            try require(before != after, "Actual change")
            try require(session.undo() != nil, "Undo")
            try compare(session, expected, logicalLimit)
            try require(session.redo() != nil, "Redo")
            expected[first] = after
            try compare(session, expected, logicalLimit)
            try session.save(dir: dir)
        }
        do {
            let session = try CanvasSession.open(dir: dir)
            defer { session.releaseCanvas() }
            try require(session.drawWithoutWindow(), "Saved result reopens")
            try compare(session, expected, logicalLimit)
        }
    }

    /// Return true to consume only the explicit witness argument instead of ScreenCapture.
    static func start() -> Bool {
        guard ProcessInfo.processInfo.arguments.contains("-pocket-memory-witness") else { return false }
        if started { return true }
        started = true
        let restore = PocketResourcePolicy.shared.installedBytes
        DispatchQueue.global(qos: .userInitiated).async {
            let result = onBigStack { Result {
                try require(restore > 0, "Finite installed startup budget")
                try checkProfiles()
                try nativeWork(restoreBudget: restore)
            } }
            DispatchQueue.main.async {
                switch result {
                case .failure(let error):
                    AppLog.error("pocket-witness", "POCKET_MEMORY_FAIL: \(error)")
                case .success:
                    // Real bounded mailbox. The main queue cannot run the worker's completion
                    // while this burst enqueues; 32 requests must become one + one.
                    let queue = PocketTrimQueue.shared
                    guard queue.idle else {
                        AppLog.error("pocket-witness", "POCKET_MEMORY_FAIL: trim mailbox not initially idle")
                        return
                    }
                    let before = queue.completed
                    for _ in 0..<32 { queue.request(session: nil) }
                    Task { @MainActor in
                        for _ in 0..<500 where !queue.idle {
                            try? await Task.sleep(for: .milliseconds(10))
                        }
                        guard queue.idle, queue.completed == before + 2 else {
                            AppLog.error("pocket-witness", "POCKET_MEMORY_FAIL: trim mailbox was not bounded")
                            return
                        }
                        // Actual RootView warning observer while gallery is showing, not an
                        // Apple jetsam event. Its handler now trims even without an open model.
                        let prior = queue.completed
                        NotificationCenter.default.post(name: UIApplication.didReceiveMemoryWarningNotification, object: nil)
                        for _ in 0..<500 where queue.completed == prior || !queue.idle {
                            try? await Task.sleep(for: .milliseconds(10))
                        }
                        guard queue.idle, queue.completed > prior else {
                            AppLog.error("pocket-witness", "POCKET_MEMORY_FAIL: gallery warning not serviced")
                            return
                        }
                        AppLog.info("pocket-witness", "POCKET_MEMORY_PASS: native save/open/trim, exact 12 full-resolution layer digests, undo/redo, 32->2 mailbox, gallery warning")
                    }
                }
            }
        }
        return true
    }
}
#endif
