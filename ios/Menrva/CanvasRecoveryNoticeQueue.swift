import Foundation

/// Main-thread presentation only. Ordinary notices still replace the current band immediately;
/// the distinct actionable warnings admitted by the recovery watch have their own turns.
struct CanvasRecoveryNoticeQueue {
    struct Material: Equatable {
        let id = UUID()
        let text: String
    }

    private var waitingBands: [String] = []
    private var activeBand: Notice?
    private var waitingMaterials: [Material] = []
    private(set) var material: Material?
    private var fadingMaterial: UUID?
    private var retired = false

    var materialID: UUID? { material?.id ?? fadingMaterial }
    var blocksBand: Bool { material != nil || fadingMaterial != nil || !waitingMaterials.isEmpty }

    mutating func offer(save: String?, failure: String?, material text: String?) {
        guard !retired else { return }
        // Coalesce the same still-pending words, not distinct failures or a later warning
        // after the old one has had its turn. A save warning is first within the same receipt.
        for words in [save, failure].compactMap({ $0 }) where !words.isEmpty {
            if activeBand?.text != words, !waitingBands.contains(words) {
                waitingBands.append(words)
            }
        }
        if let text, !text.isEmpty, material?.text != text, !waitingMaterials.contains(where: { $0.text == text }) {
            waitingMaterials.append(Material(text: text))
        }
        nextMaterial()
    }

    private mutating func nextMaterial() {
        guard material == nil, fadingMaterial == nil, !waitingMaterials.isEmpty else { return }
        material = waitingMaterials.removeFirst()
    }

    /// The same title on another material alert is not permission to replace this one's text.
    mutating func dismissMaterial(_ id: UUID) -> Bool {
        guard !retired, material?.id == id else { return false }
        material = nil
        fadingMaterial = id
        return true
    }

    mutating func finishMaterialFade(_ id: UUID) -> Bool {
        guard !retired, fadingMaterial == id else { return false }
        fadingMaterial = nil
        nextMaterial()
        return true
    }

    mutating func nextBand(visible: Notice?, id: Int) -> Notice? {
        guard !retired, !blocksBand, visible == nil, activeBand == nil, !waitingBands.isEmpty else { return nil }
        let next = Notice(text: waitingBands.removeFirst(), id: id, warning: true)
        activeBand = next
        return next
    }

    func ownsBand(_ visible: Notice?) -> Bool {
        guard let activeBand else { return false }
        return activeBand == visible
    }

    /// An ordinary notice or a material alert interrupts only the exact visible recovery band.
    /// Its next turn starts from the normal warning duration with a new Notice id.
    @discardableResult
    mutating func interruptBand(_ visible: Notice?) -> Bool {
        guard let activeBand, ownsBand(visible) else { return false }
        self.activeBand = nil
        waitingBands.removeAll { $0 == activeBand.text }
        waitingBands.insert(activeBand.text, at: 0)
        return true
    }

    mutating func finishBand(_ visible: Notice) {
        if ownsBand(visible) { activeBand = nil }
    }

    mutating func revoke() {
        retired = true
        activeBand = nil
        waitingBands.removeAll()
        material = nil
        fadingMaterial = nil
        waitingMaterials.removeAll()
    }
}
