/// The phone dismisses ordinary panels instead of starting an artwork stroke.
/// Keep every physical touch of that gesture swallowed until it lifts or cancels,
/// including a second finger which lands after the panel itself has disappeared.
struct PocketPanelTouchGate<Key: Hashable> {
    private(set) var held: Set<Key> = []
    var swallowing: Bool { !held.isEmpty }

    @discardableResult
    mutating func begin(_ keys: Set<Key>, dismiss: Bool, live: Set<Key> = []) -> Bool {
        guard !keys.isEmpty, dismiss || swallowing else { return false }
        held.formUnion(keys)
        held.formUnion(live)
        return true
    }

    /// Returns whether the event still belonged to a dismissed canvas gesture. UIKit can report
    /// the last old touch ending and a replacement beginning in separate callbacks for one event.
    /// Adopt that event's other live canvas touches BEFORE retiring its ended/cancelled keys.
    @discardableResult
    mutating func finish(_ keys: Set<Key>, live: Set<Key> = []) -> Bool {
        guard swallowing else { return false }
        held.formUnion(live)
        held.subtract(keys)
        return true
    }

    mutating func reset() { held.removeAll() }
}

extension Panel {
    /// The same policy as Android Pocket: tools' own adjustment sheets stay over
    /// the canvas. Only the four ordinary sheets consume a canvas dismissal gesture.
    var pocketConsumesCanvasTouch: Bool {
        switch self {
        case .brushes, .layers, .color, .actions: true
        case .none, .adjustments: false
        }
    }
}
