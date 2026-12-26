import Observation
import SwiftUI
import UIKit

/// One app engine and one @main. The iPhone target explicitly selects its own presentation.
enum MenrvaEdition {
    #if MENRVA_POCKET
    static let isPocket = true
    #else
    static let isPocket = false
    #endif
}

/// A keyboard's obstruction still covered by a whole-window layout. A resized layout may already
/// have made room for the keyboard; subtract that first, never subtract the obstruction twice.
func pocketResidualKeyboard(windowHeight: CGFloat, layoutHeight: CGFloat, keyboardHeight: CGFloat) -> CGFloat {
    guard windowHeight.isFinite, layoutHeight.isFinite, keyboardHeight.isFinite, windowHeight > 0,
          layoutHeight > 0, keyboardHeight > 0 else { return 0 }
    return max(0, min(windowHeight, keyboardHeight) - max(0, windowHeight - layoutHeight))
}

/// CanvasHost remains edge-to-edge, while phone controls keep out of cutouts, system gestures
/// and a docked keyboard. The existing interface coordinates may be scaled by a plugin.
@Observable
final class PocketWindowInsets {
    private static let shared = PocketWindowInsets()
    private var keyboardFrame = CGRect.null

    private init() {
        NotificationCenter.default.addObserver(forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main) { [weak self] note in
            self?.keyboardFrame = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue ?? .null
        }
        NotificationCenter.default.addObserver(forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main) { [weak self] _ in
            self?.keyboardFrame = .null
        }
    }

    static func current(_ place: GeometryProxy, scale: CGFloat) -> EdgeInsets {
        shared.insets(place, scale: scale)
    }

    private func insets(_ place: GeometryProxy, scale: CGFloat) -> EdgeInsets {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        let window = scene?.windows.first { $0.isKeyWindow }
        let safe = window?.safeAreaInsets ?? .zero
        let geometry = place.safeAreaInsets
        var keyboard: CGFloat = 0
        if let window, !keyboardFrame.isNull, !keyboardFrame.isInfinite {
            let covered = window.bounds.intersection(window.convert(keyboardFrame, from: nil as UIWindow?))
            // A floating keyboard isn't an all-width dock. Do not move every control away
            // from a small partial obstruction; the system's ordinary input focus still applies.
            if !covered.isNull, covered.maxY >= window.bounds.maxY - 1,
               covered.width >= window.bounds.width * 0.75 {
                keyboard = pocketResidualKeyboard(windowHeight: window.bounds.height, layoutHeight: place.size.height, keyboardHeight: covered.height)
            }
        }
        let points = scale.isFinite && scale > 0 ? scale : 1
        return EdgeInsets(top: max(geometry.top, safe.top) / points,
                          leading: max(geometry.leading, safe.left) / points,
                          bottom: max(max(geometry.bottom, safe.bottom), keyboard) / points,
                          trailing: max(geometry.trailing, safe.right) / points)
    }
}
