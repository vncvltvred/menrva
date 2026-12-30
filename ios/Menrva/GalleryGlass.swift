import SwiftUI

/// Use the platform's material only for Gallery controls, not the artwork or its previews.
/// The existing interface colours are also the fallback on iOS 17–18 and older SDKs.
private struct GalleryControlSurface<S: InsettableShape>: ViewModifier {
    let shape: S
    let outline: Bool
    let accent: Bool
    let enabled: Bool
    let interactive: Bool
    let filledFallback: Bool

    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    private var fallbackFill: Color {
        if accent { return Pc.accent }
        // As Pc.capsule, but fully opaque when requested by Accessibility.
        if reduceTransparency {
            return Color(argb: Look.shared.light ? 0xFFF7_F7F7 : 0xFF1C_1C1C)
        }
        return Pc.capsule
    }

    @ViewBuilder
    private func fallback(_ content: Content) -> some View {
        if filledFallback {
            content
                .background(shape.fill(fallbackFill))
                .overlay {
                    if outline {
                        shape.strokeBorder(Pc.capsuleEdge, lineWidth: 1)
                    }
                }
        } else {
            content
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

/// A dismiss control's label only: its owner retains the Button or tap gesture and hit target.
/// On iOS 26 the glass makes the circle, so use a plain cross rather than a filled-circle glyph.
/// Keep the caller's original label and opaque surface when glass is unavailable or disabled.
struct GalleryDismissFace<Legacy: View>: View {
    let diameter: CGFloat
    let symbolSize: CGFloat
    let scheme: ColorScheme?
    let legacy: Legacy

    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    init(diameter: CGFloat, symbolSize: CGFloat, scheme: ColorScheme? = nil, @ViewBuilder legacy: () -> Legacy) {
        self.diameter = diameter
        self.symbolSize = symbolSize
        self.scheme = scheme
        self.legacy = legacy()
    }

    @ViewBuilder
    var body: some View {
#if compiler(>=6.2)
        if #available(iOS 26.0, *), !reduceTransparency {
            Image(systemName: "xmark")
                .font(.system(size: symbolSize, weight: .semibold))
                .foregroundStyle(.primary)
                .frame(width: diameter, height: diameter)
                .glassEffect(.regular.interactive(true), in: Circle())
                .environment(\.colorScheme, scheme ?? (Look.shared.light ? .light : .dark))
        } else {
            legacy
        }
#else
        legacy
#endif
    }
}

/// A swiped card's individual control face, not the card or artwork itself.
/// Destructive and disabled actions remain solid and keep their existing ink.
private struct GallerySwipeControlSurface<S: InsettableShape>: ViewModifier {
    let shape: S
    let destructive: Bool
    let enabled: Bool
    let fallbackInk: Color
    let fallbackFill: Color

    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    private func fallback(_ content: Content) -> some View {
        content
            .foregroundStyle(fallbackInk)
            .background(shape.fill(fallbackFill))
    }

    @ViewBuilder
    func body(content: Content) -> some View {
#if compiler(>=6.2)
        if #available(iOS 26.0, *), !reduceTransparency, !destructive, enabled {
            content
                .foregroundStyle(.primary)
                .glassEffect(.regular.interactive(true), in: shape)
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
    /// On an already solid Gallery background, an originally bare glyph can remain bare
    /// on older systems or when Reduce Transparency is enabled.
    func galleryControlSurface<S: InsettableShape>(
        in shape: S,
        outline: Bool = false,
        accent: Bool = false,
        enabled: Bool = true,
        interactive: Bool = true,
        filledFallback: Bool = true
    ) -> some View {
        modifier(GalleryControlSurface(
            shape: shape, outline: outline, accent: accent, enabled: enabled, interactive: interactive,
            filledFallback: filledFallback
        ))
    }

    func gallerySwipeControlSurface<S: InsettableShape>(
        in shape: S,
        destructive: Bool = false,
        enabled: Bool = true,
        fallbackInk: Color,
        fallbackFill: Color
    ) -> some View {
        modifier(GallerySwipeControlSurface(
            shape: shape, destructive: destructive, enabled: enabled,
            fallbackInk: fallbackInk, fallbackFill: fallbackFill
        ))
    }

    func galleryControlGroup() -> some View {
        modifier(GalleryControlGroup())
    }
}
