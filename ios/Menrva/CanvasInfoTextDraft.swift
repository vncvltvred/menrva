import Foundation

/// The core trims then keeps 256 Unicode scalars on Done. Do not truncate a draft
/// by extended grapheme count, or turn an untouched imported string into an edit.
struct CanvasInfoTextDraft: Equatable {
    private let original: String
    private(set) var text: String

    init(_ original: String) {
        self.original = original
        text = original
    }

    mutating func change(_ value: String) {
        text = value
    }

    /// Swift String == uses canonical equivalence. Artwork metadata retains exact bytes.
    func edit() -> String? {
        original.utf8.elementsEqual(text.utf8) ? nil : text
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.original.utf8.elementsEqual(rhs.original.utf8) && lhs.text.utf8.elementsEqual(rhs.text.utf8)
    }
}
