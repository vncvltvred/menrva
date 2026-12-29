import SwiftUI

/// Use the platform's material only for Gallery controls, not the artwork or its previews.
/// The existing interface colours are also the fallback on iOS 17–18 and older SDKs.
private struct GalleryControlSurface<S: InsettableShape>: ViewModifier {
    let shape: S
    let outline: Bool
    let accent: Bool
    let enabled: Bool
    let interactive: Bool

    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    private var fallbackFill: Color {
        if accent { return Pc.accent }
        // As Pc.capsule, but fully opaque when requested by Accessibility.
        if reduceTransparency {
            return Color(argb: Look.shared.light ? 0xFFF7_F7F7 : 0xFF1C_1C1C)
        }
        return Pc.capsule
    }

    private func fallback(_ content: Content) -> some View {
        content
            .background(shape.fill(fallbackFill))
            .overlay {
                if outline {
                    shape.strokeBorder(Pc.capsuleEdge, lineWidth: 1)
                }
            }
    }

    @ViewBuilder
    func body(content: Content) -> some View {
#if compiler(>=6.2)
        if #available(iOS 26.0, *), !reduceTransparency, !accent, enabled {
            content
                .glassEffect(.regular.interactive(interactive), in: shape)
                .environment(\.colorScheme, Look.shared.light ? .light : .dark)
        } else {
            fallback(content)
        }
#else
        fallback(content)
#endif
    }
}

/// Render neighbouring navigation controls together without merging their distinct hit targets.
private struct GalleryControlGroup: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    @ViewBuilder
    func body(content: Content) -> some View {
#if compiler(>=6.2)
        if #available(iOS 26.0, *), !reduceTransparency {
            GlassEffectContainer(spacing: 0) { content }
        } else {
            content
        }
#else
        content
#endif
    }
}

extension View {
    func galleryControlSurface<S: InsettableShape>(
        in shape: S,
        outline: Bool = false,
        accent: Bool = false,
        enabled: Bool = true,
        interactive: Bool = true
    ) -> some View {
        modifier(GalleryControlSurface(
            shape: shape, outline: outline, accent: accent, enabled: enabled, interactive: interactive
        ))
    }

    func galleryControlGroup() -> some View {
        modifier(GalleryControlGroup())
    }
}
