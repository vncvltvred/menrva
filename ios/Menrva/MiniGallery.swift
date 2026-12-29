import SwiftUI
import UIKit

/// The phone edition uses real safe-area window points, even when the interface is scaled by a plugin.
/// Its gallery keeps two columns upright, three across a wider landscape window, and a reachable
/// bottom bar. A tiny split/landscape width wraps the commands instead of shrinking their targets.
struct MiniGalleryMetrics {
    let size: CGSize
    let scale: CGFloat
    var unit: CGFloat { 1 / max(scale.isFinite && scale > 0 ? scale : 1, 0.01) }
    var physicalWidth: CGFloat { size.width / unit }
    var physicalHeight: CGFloat { size.height / unit }
    var columns: Int {
        physicalWidth >= 490 && physicalWidth > physicalHeight ? 3 : physicalWidth >= 280 ? 2 : 1
    }
    var target: CGFloat { 44 * unit }
    var margin: CGFloat { 12 * unit }
    var gap: CGFloat { 4 * unit }
    var commandsPerRow: Int { max(1, min(6, Int(max((size.width - 2 * margin + gap) / (target + gap), 1)))) }
}

enum MiniGalleryCommand: String, Hashable {
    case select, files, photo, new, stack, preview, share, duplicate, delete, done
    var title: String {
        switch self {
        case .select: tr("Select")
        case .files: tr("Import")
        case .photo: tr("Photo")
        case .new: tr("New canvas")
        case .stack: tr("Stack")
        case .preview: tr("Preview")
        case .share: tr("Share")
        case .duplicate: tr("Duplicate")
        case .delete: tr("Delete")
        case .done: tr("Done")
        }
    }
    var glyph: String {
        switch self {
        case .select: "checkmark.circle"
        case .files: "folder"
        case .photo: "photo.on.rectangle"
        case .new: "plus"
        case .stack: "square.stack"
        case .preview: "eye"
        case .share: "square.and.arrow.up"
        case .duplicate: "plus.square.on.square"
        case .delete: "trash"
        case .done: "checkmark"
        }
    }
}

/// Actual phone toolbar, independent of the iPad header capsule. All selectors invoke the
/// GalleryView's existing callbacks; a wrapped row is reachable at the window's foot.
struct MiniGalleryToolbar: View {
    let metrics: MiniGalleryMetrics
    let selecting: Bool
    let inStack: Bool
    let canAct: (MiniGalleryCommand) -> Bool
    let action: (MiniGalleryCommand) -> Void

    private var commands: [MiniGalleryCommand] {
        if selecting {
            return (inStack ? [MiniGalleryCommand]() : [.stack]) + [.preview, .share, .duplicate, .delete, .done]
        }
        return [.select, .files, .photo, .new]
    }

    var body: some View {
        let list = commands
        let count = metrics.commandsPerRow
        VStack(alignment: .trailing, spacing: metrics.gap) {
            ForEach(Array(stride(from: 0, to: list.count, by: count)), id: \.self) { first in
                HStack(spacing: metrics.gap) {
                    ForEach(Array(list[first ..< min(first + count, list.count)]), id: \.self) { command in
                        let accent = command == .done
                        let enabled = canAct(command)
                        Button { action(command) } label: {
                            Image(systemName: command.glyph)
                                .font(.system(size: 22 * metrics.unit, weight: .medium))
                                .foregroundStyle(accent ? Color.white : enabled ? Pc.galleryTitle : Pc.gallerySize)
                                .frame(width: metrics.target, height: metrics.target)
                                .galleryControlSurface(in: Circle(), accent: accent, enabled: enabled)
                                .contentShape(Circle())
                        }
                        .buttonStyle(.plain)
                        .disabled(!enabled)
                        .accessibilityLabel(command.title)
                        .accessibilityIdentifier("pocket.gallery.\(command.rawValue)")
                    }
                }
            }
        }
        .galleryControlGroup()
        .padding(.horizontal, metrics.margin)
        .padding(.vertical, metrics.gap)
        .frame(maxWidth: .infinity, alignment: .trailing)
        .background(Pc.galleryBackground)
    }
}

struct MiniGalleryHeader: View {
    let metrics: MiniGalleryMetrics
    let stack: String?
    let backLit: Bool
    let onBackPlaced: (CGRect) -> Void
    let onBack: () -> Void
    let onAbout: () -> Void

    var body: some View {
        HStack(spacing: metrics.gap) {
            if let stack {
                let tint = backLit ? Pc.accent : Pc.galleryTitle
                Button(action: onBack) {
                    HStack(spacing: metrics.gap) {
                        Image(systemName: "chevron.left")
                            .font(.system(size: 20 * metrics.unit, weight: .semibold))
                            .frame(width: metrics.target, height: metrics.target)
                            .galleryControlSurface(in: Circle(), accent: backLit, interactive: false, filledFallback: false)
                        Text(verbatim: stack)
                            .font(.system(size: 25 * metrics.unit, weight: .bold))
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                    .foregroundStyle(tint)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .background {
                        GeometryReader { place in
                            Color.clear.onChange(of: place.frame(in: .global), initial: true) { _, frame in
                                onBackPlaced(Interface.shared.rect(frame))
                            }
                        }
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("Back") + ", " + stack)
                .accessibilityIdentifier("pocket.gallery.back")
            } else {
                (Text(verbatim: tr("Menrva")).bold() + Text(verbatim: " " + tr("Mini")))
                    .font(.system(size: 29 * metrics.unit))
                    .foregroundStyle(Pc.galleryTitle)
                    .lineLimit(1)
                    .minimumScaleFactor(0.55)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("pocket.gallery.wordmark")
                Button(action: onAbout) {
                    Image(systemName: "info.circle")
                        .font(.system(size: 24 * metrics.unit))
                        .foregroundStyle(Pc.galleryTitle)
                        .frame(width: metrics.target, height: metrics.target)
                        .galleryControlSurface(in: Circle(), filledFallback: false)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("About Menrva"))
                .accessibilityIdentifier("pocket.gallery.about")
            }
        }
        .padding(.horizontal, metrics.margin)
        .frame(minHeight: 52 * metrics.unit)
    }
}

/// Phone swipe actions fit a two-column card without relying on the wider iPad pills.
struct MiniGalleryCellActions: View {
    let unit: CGFloat
    let onShare: () -> Void
    let onDuplicate: () -> Void
    let onDelete: () -> Void
    var onEarlier: (() -> Void)?
    var earlierBusy = false

    // These controls sit over the dimmed thumbnail; keep the non-glass face opaque.
    private var neutralSwipeFill: Color {
        Color(argb: Look.shared.light ? 0xFFF7_F7F7 : 0xFF1C_1C1C)
    }

    private func action(_ name: String, glyph: String, destructive: Bool = false, enabled: Bool = true, performed: @escaping () -> Void) -> some View {
        Button(action: performed) {
            Image(systemName: glyph)
                .font(.system(size: 20 * unit, weight: .medium))
                .frame(width: 44 * unit, height: 44 * unit)
                .gallerySwipeControlSurface(
                    in: RoundedRectangle(cornerRadius: 9 * unit),
                    destructive: destructive, enabled: enabled,
                    fallbackInk: destructive ? Color.white : Pc.galleryTitle,
                    fallbackFill: destructive ? Color.red : neutralSwipeFill
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .accessibilityLabel(name)
    }

    var body: some View {
        VStack(spacing: 3 * unit) {
            HStack(spacing: 3 * unit) {
                action(tr("Share"), glyph: "square.and.arrow.up", performed: onShare)
                action(tr("Duplicate"), glyph: "plus.square.on.square", performed: onDuplicate)
            }
            HStack(spacing: 3 * unit) {
                if let onEarlier {
                    action(tr("Earlier copy"), glyph: "clock.arrow.circlepath", enabled: !earlierBusy, performed: onEarlier)
                }
                action(tr("Delete"), glyph: "trash", destructive: true, performed: onDelete)
            }
        }
        .galleryControlGroup()
    }
}

/// A bounded, scrollable bottom sheet. It is deliberately within the phone safe area and
/// uses native SwiftUI Buttons rather than a tiny floating iPad popover.
struct MiniGallerySheet<Content: View>: View {
    let size: CGSize
    let unit: CGFloat
    let title: String
    let onClose: () -> Void
    let content: Content

    init(size: CGSize, unit: CGFloat, title: String, onClose: @escaping () -> Void, @ViewBuilder content: () -> Content) {
        self.size = size
        self.unit = unit
        self.title = title
        self.onClose = onClose
        self.content = content()
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.opacity(0.55).ignoresSafeArea()
                .contentShape(Rectangle())
                .onTapGesture(perform: onClose)
            VStack(spacing: 0) {
                HStack {
                    Text(verbatim: title)
                        .font(.system(size: 22 * unit, weight: .bold))
                        .foregroundStyle(Pc.panelTitle)
                        .lineLimit(2)
                    Spacer(minLength: 2 * unit)
                    Button(action: onClose) {
                        GalleryDismissFace(diameter: 44 * unit, symbolSize: 17 * unit) {
                            Image(systemName: "xmark.circle.fill")
                                .font(.system(size: 23 * unit))
                                .foregroundStyle(Pc.panelTitle)
                                .frame(width: 44 * unit, height: 44 * unit)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(tr("Close"))
                    .accessibilityIdentifier("pocket.gallery.sheet.close")
                }
                .padding(.horizontal, 16 * unit)
                ScrollView {
                    VStack(spacing: 0) { content }
                        .padding(.bottom, 10 * unit)
                }
                .scrollIndicators(.visible)
                .accessibilityIdentifier("pocket.gallery.sheet.scroll")
            }
            .frame(width: max(min(size.width - 16 * unit, 520 * unit), 1))
            .frame(maxHeight: max(size.height - 16 * unit, 1))
            .background(RoundedRectangle(cornerRadius: 22 * unit).fill(Pc.galleryPopover))
            .padding(.bottom, 4 * unit)
            .accessibilityAddTraits(.isModal)
        }
    }
}

struct MiniGalleryRow: View {
    let title: String
    var detail: String? = nil
    let unit: CGFloat
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 3 * unit) {
                Text(verbatim: title)
                    .font(.system(size: 17 * unit, weight: .medium))
                    .foregroundStyle(Pc.panelTitle)
                    .lineLimit(2)
                if let detail {
                    Text(verbatim: detail)
                        .font(.system(size: 12 * unit))
                        .foregroundStyle(Pc.gallerySize)
                        .lineLimit(2)
                }
            }
            .padding(.horizontal, 16 * unit)
            .padding(.vertical, 8 * unit)
            .frame(maxWidth: .infinity, minHeight: 44 * unit, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.5)
    }
}

struct MiniNewCanvasSheet: View {
    let model: GalleryModel
    let metrics: MiniGalleryMetrics
    let pixelSize: CGSize
    let onClose: () -> Void
    @State private var clipboard: GalleryModel.ClipboardPicture?

    var body: some View {
        let u = metrics.unit
        let w = UInt32(max(min(pixelSize.width.rounded(), CGFloat(UInt32.max)), 1))
        let h = UInt32(max(min(pixelSize.height.rounded(), CGFloat(UInt32.max)), 1))
        MiniGallerySheet(size: metrics.size, unit: u, title: tr("New canvas"), onClose: onClose) {
            MiniGalleryRow(title: tr("Screen Size"), detail: tr("{0} × {1}px", w, h), unit: u) {
                onClose()
                model.newCanvas(width: w, height: h)
            }
            .accessibilityIdentifier("pocket.gallery.new.screen")
            MiniGalleryRow(title: tr("Custom Canvas"), unit: u) { model.openCustom() }
                .accessibilityIdentifier("pocket.gallery.new.custom")
            if let clipboard {
                MiniGalleryRow(title: tr("Clipboard"), detail: tr("{0} × {1}px", clipboard.width, clipboard.height), unit: u) {
                    onClose()
                    model.newFromPicture(clipboard.image.pngData())
                }
            }
            ForEach(model.presets.indices, id: \.self) { index in
                let preset = model.presets[index]
                HStack(spacing: 0) {
                    MiniGalleryRow(title: preset.name, detail: presetLabel(preset: preset) + " · " + profileChip(profile: preset.profile), unit: u) {
                        onClose()
                        model.newCanvas(preset)
                    }
                    Menu {
                        Button(tr("Edit")) { model.openCustom(index) }
                        Button(tr("Delete"), role: .destructive) { model.deletePreset(index) }
                    } label: {
                        Image(systemName: "ellipsis")
                            .foregroundStyle(Pc.panelTitle)
                            .frame(width: 44 * u, height: 44 * u)
                    }
                    .accessibilityLabel(tr("More") + ", " + preset.name)
                    .padding(.trailing, 6 * u)
                }
                Divider()
            }
            let kinds = PluginsModel.shared.store.kinds()
            ForEach(kinds.indices, id: \.self) { index in
                let kind = kinds[index]
                MiniGalleryRow(title: kind.label, detail: tr("{0} × {1}px", w, h), unit: u) {
                    onClose()
                    model.newCanvas(width: w, height: h, kind: kind.key)
                }
            }
        }
        .onAppear { clipboard = GalleryModel.clipboardPicture() }
        .onReceive(NotificationCenter.default.publisher(for: UIPasteboard.changedNotification)) { _ in
            clipboard = GalleryModel.clipboardPicture()
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            clipboard = GalleryModel.clipboardPicture()
        }
    }
}

struct MiniGalleryFormats: View {
    let share: GalleryShare
    let metrics: MiniGalleryMetrics
    let onClose: () -> Void
    let onPick: (String) -> Void

    var body: some View {
        MiniGallerySheet(size: metrics.size, unit: metrics.unit, title: tr("Image Format"), onClose: onClose) {
            ForEach(GalleryModel.shareFormats, id: \.self) { format in
                MiniGalleryRow(title: GalleryModel.formatTitle(format), unit: metrics.unit,
                    enabled: !(share.ofModel && format == "Procreate")) { onPick(format) } // i18n: literal (external file format)
                    .accessibilityIdentifier("pocket.gallery.format.\(format)")
                Divider()
            }
        }
    }
}

/// Phone alerts retain the exact shared AlertContent and callbacks, but stack buttons and
/// scroll long translations/message text instead of using the iPad's fixed three-wide panel.
struct MiniGalleryAlert: View {
    let content: AlertContent?
    let onCancel: () -> Void
    let onAction: () -> Void
    let onExtra: () -> Void
    let onFirst: (() -> Void)?

    var body: some View {
        if let c = content {
            GeometryReader { place in
                MiniGallerySheet(size: place.size, unit: 1, title: c.title, onClose: onCancel) {
                    if !c.message.isEmpty {
                        Text(verbatim: c.message).font(.body).foregroundStyle(Pc.panelTitle)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 16).padding(.vertical, 10)
                    }
                    if !c.alone {
                        MiniGalleryRow(title: c.cancel, unit: 1, action: onFirst ?? onCancel)
                    }
                    if let extra = c.extra {
                        MiniGalleryRow(title: extra, unit: 1, action: onExtra)
                    }
                    Button(role: c.destructive ? .destructive : nil, action: onAction) {
                        Text(verbatim: c.action).font(.body.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(c.destructive ? .red : Pc.accent)
                    .padding(.horizontal, 16)
                }
            }
        }
    }
}

struct MiniGalleryProgress: View {
    let shown: ProgressShown?
    let title: String
    let onCancel: (() -> Void)?
    var body: some View {
        if let state = shown {
            GeometryReader { place in
                ZStack {
                    Color.black.opacity(0.6).ignoresSafeArea().contentShape(Rectangle())
                    ScrollView {
                        VStack(spacing: 16) {
                            Text(verbatim: title).font(.title2.weight(.bold))
                            if let detail = state.detail {
                                Text(verbatim: detail).font(.body).lineLimit(3)
                            }
                            ProgressView(value: Double(min(max(state.progress, 0), 1)))
                                .tint(Pc.accent)
                            if !state.done, let onCancel {
                                Button(tr("Cancel"), action: onCancel)
                                    .frame(maxWidth: .infinity, minHeight: 44)
                            }
                        }
                        .foregroundStyle(Pc.panelTitle)
                        .padding(20)
                    }
                    .frame(width: max(min(place.size.width - 24, 340), 1))
                    .frame(maxHeight: max(min(place.size.height - 20, 220), 1))
                    .background(RoundedRectangle(cornerRadius: 20).fill(Pc.galleryPopover))
                    .accessibilityAddTraits(.isModal)
                }
            }
        }
    }
}

struct MiniGalleryAbout: View {
    let onRecover: () -> Void
    let onClose: () -> Void

    var body: some View {
        GeometryReader { place in
            MiniGallerySheet(size: place.size, unit: 1, title: tr("Menrva") + " " + tr("Mini"), onClose: onClose) {
                if let mark = UIImage(named: "procraft_mark.png") {
                    Image(uiImage: mark).resizable().scaledToFit().frame(width: 104, height: 104)
                        .clipShape(RoundedRectangle(cornerRadius: 24))
                }
                Text(verbatim: tr("Version {0} Build {1}", Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "", Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""))
                    .font(.subheadline).foregroundStyle(Pc.gallerySize)
                    .padding(.vertical, 10)
                MiniGalleryRow(title: tr("Start Gallery Recovery"), unit: 1, action: onRecover)
            }
        }
    }
}

struct MiniGalleryRename: View {
    let name: String
    let unit: CGFloat
    let onDone: (String) -> Void
    let onCancel: () -> Void
    @State private var text: String
    init(name: String, unit: CGFloat, onDone: @escaping (String) -> Void, onCancel: @escaping () -> Void) {
        self.name = name
        self.unit = unit
        self.onDone = onDone
        self.onCancel = onCancel
        _text = State(initialValue: name)
    }
    var body: some View {
        GeometryReader { place in
            MiniGallerySheet(size: place.size, unit: unit, title: tr("Rename"), onClose: onCancel) {
                TextField(tr("Name"), text: $text).textFieldStyle(.roundedBorder)
                    .font(.system(size: 16 * unit)).padding(16 * unit).submitLabel(.done)
                    .onSubmit { onDone(text) }
                MiniGalleryRow(title: tr("Done"), unit: unit, action: { onDone(text) })
            }
        }
    }
}

/// Only the phone edition adds a native accessibility action to its existing tap/lift cell.
/// The swiped card leaves its individually accessible buttons exposed.
struct MiniGalleryEntryAccess: ViewModifier {
    let mini: Bool
    let name: String
    let id: String
    let isSelected: Bool
    let activate: () -> Void

    @ViewBuilder func body(content: Content) -> some View {
        if mini {
            content.accessibilityElement(children: .combine)
                .accessibilityLabel(name)
                .accessibilityAddTraits(.isButton)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
                .accessibilityAction { activate() }
                .accessibilityIdentifier(id)
        } else {
            content
        }
    }
}
