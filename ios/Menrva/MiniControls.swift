import Foundation
import SwiftUI
import UIKit

/// Phone-only controls. The CanvasModel and its session remain the owners of all edits,
/// strokes, brush selection, undo and saved artwork. No second painting model exists.
struct MiniControlMetrics {
    let screen: CGSize
    let insets: EdgeInsets
    let target: CGFloat
    let scale: CGFloat

    init(screen: CGSize, insets: EdgeInsets, scale proposedScale: CGFloat = Interface.shared.scale) {
        self.screen = screen
        self.insets = insets
        scale = proposedScale.isFinite && proposedScale > 0 ? max(proposedScale, 0.25) : 1
        // Interface's logical points can be scaled. Keep 44 real points even when it shrinks.
        target = max(44, 44 / scale)
    }

    var width: CGFloat { max(1, screen.width - insets.leading - insets.trailing) }
    var height: CGFloat { max(1, screen.height - insets.top - insets.bottom) }
    // Landscape and keyboard compaction use the actual window, not plugin-scaled
    // logical points (a half-scale landscape still needs the compact dock).
    var compact: Bool { width > height || height * scale < 440 }
    var top: CGFloat { target + 8 }
    var slider: CGFloat { target + 20 }
    var dock: CGFloat { compact ? slider + 8 : slider + target + 12 }

    /// If the keyboard or landscape leaves very little room between bars, the sheet can
    /// cover them. Its fixed Done header and scrollable controls remain within safe area.
    func panel(dockShown: Bool) -> (height: CGFloat, bottom: CGFloat) {
        let below = dockShown ? dock : 0
        // Leave a touch-sized uncovered canvas strip in the ordinary layout so
        // an outside tap/drag is actually possible, even on short phones.
        let free = height - top - below - target - 12
        if free >= target * 3 + 16 {
            return (min(free, 520), insets.bottom + below + 6)
        }
        return (max(1, min(height - 8, 520)), insets.bottom + 4)
    }
}

extension CanvasModel {
    var miniFullScreen: Bool {
        studio.isOpen || timeLapse.replaying || animatedExport != nil ||
            scene.animatedExport != nil || scene.studioOpen || canvasInfoOpen ||
            gestureControlsOpen || crop.shown != nil
    }

    var miniDockShown: Bool {
        !barsHidden && !miniFullScreen && !transforming && !selecting && !adjusting &&
            !recoloring && !scene.placing && text.info == nil && opacityLayer == nil && picking == nil &&
            animationAssist.settings == nil
    }
}

private struct MiniTap<Label: View>: View {
    let title: String
    let identifier: String
    let target: CGFloat
    var selected = false
    var enabled = true
    var value: String? = nil
    let action: () -> Void
    let label: () -> Label

    init(title: String, identifier: String, target: CGFloat, selected: Bool = false,
         enabled: Bool = true, value: String? = nil, action: @escaping () -> Void,
         @ViewBuilder label: @escaping () -> Label) {
        self.title = title
        self.identifier = identifier
        self.target = target
        self.selected = selected
        self.enabled = enabled
        self.value = value
        self.action = action
        self.label = label
    }

    var body: some View {
        Button(action: action) {
            label()
                .frame(width: target, height: target)
                .background {
                    if selected {
                        RoundedRectangle(cornerRadius: 10).fill(Pc.accent.opacity(0.18))
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.42)
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityValue(Text(verbatim: value ?? ""))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(identifier)
    }
}

/// Primarily two small bars, not a full-screen glass view. The empty canvas between
/// them has no hit target here, leaving the actual CanvasHost's input to work normally.
struct MiniCanvasChrome: View {
    let model: CanvasModel
    let screen: CGSize
    let insets: EdgeInsets

    private func icon(_ icon: PcIcon, label: String, id: String, target: CGFloat,
                      selected: Bool = false, enabled: Bool = true, action: @escaping () -> Void) -> some View {
        MiniTap(title: label, identifier: id, target: target, selected: selected, enabled: enabled, action: action) {
            PcIconView(icon, size: min(32, target - 8), color: selected ? Pc.accent : Pc.barGlyph)
        }
    }

    private func top(_ m: MiniControlMetrics) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: 0) {
                MiniTap(title: tr("Gallery"), identifier: "pocket.gallery", target: m.target,
                          action: { [weak model] in model?.onClose() }) {
                    Image(systemName: "square.grid.2x2").font(.system(size: 22, weight: .medium))
                        .foregroundStyle(Pc.barGlyph)
                }
                icon(PcIcons.actions, label: tr("Actions"), id: "pocket.actions", target: m.target,
                     selected: model.panel == .actions) { model.toggle(.actions) }
                icon(PcIcons.adjustments, label: tr("Adjustments"), id: "pocket.adjustments", target: m.target,
                     selected: model.panel == .adjustments || model.adjusting || model.recoloring) { model.toggle(.adjustments) }
                icon(PcIcons.selection, label: tr("Selection"), id: "pocket.selection", target: m.target,
                     selected: model.selecting) { model.toggleSelecting() }
                icon(PcIcons.transform, label: tr("Transform"), id: "pocket.transform", target: m.target,
                     selected: model.transforming) { model.toggleTransform() }
                icon(PcIcons.undo, label: tr("Undo"), id: "pocket.undo", target: m.target,
                     enabled: model.canUndo) { model.undoByPerson() }
                icon(PcIcons.redo, label: tr("Redo"), id: "pocket.redo", target: m.target,
                     enabled: model.canRedo) { model.redoByPerson() }
                // While Animation Assist owns the bottom timeline, keep painting controls
                // in the horizontally scrollable top bar rather than covering its frames.
                if model.animationAssist.settings != nil && !model.transforming && !model.selecting && !model.adjusting {
                    tools(m)
                    Slider(value: Binding(get: { model.size }, set: { model.changeSize($0) }), in: 0...1)
                        .tint(Pc.accent).frame(width: m.target * 2.5, height: m.target)
                        .accessibilityLabel(Text(verbatim: tr("Size")))
                        .accessibilityIdentifier("pocket.size")
                    Slider(value: Binding(get: { model.opacity }, set: { model.changeOpacity($0) }), in: 0...1)
                        .tint(Pc.accent).frame(width: m.target * 2.5, height: m.target)
                        .accessibilityLabel(Text(verbatim: tr("Opacity")))
                        .accessibilityIdentifier("pocket.opacity")
                }
                MiniTap(title: tr("Hide or show the interface"), identifier: "pocket.hide", target: m.target,
                          action: { model.toggleBars() }) {
                    Image(systemName: "arrow.down.right.and.arrow.up.left").font(.system(size: 20, weight: .medium))
                        .foregroundStyle(Pc.barGlyph)
                }
            }
            .frame(minWidth: m.width, alignment: .center)
        }
        .scrollIndicators(.hidden)
        .frame(width: m.width, height: m.top)
        .background(Pc.bar, in: RoundedRectangle(cornerRadius: 13))
        .accessibilityIdentifier("pocket.topBar")
    }

    private func tools(_ m: MiniControlMetrics) -> some View {
        let tool = model.strokeTool ?? model.tool
        return HStack(spacing: 0) {
            icon(PcIcons.brush, label: tr("Paint"), id: "pocket.paint", target: m.target,
                 selected: tool == .paint) { model.toolPressed(.paint) }
            icon(PcIcons.smudge, label: tr("Smudge"), id: "pocket.smudge", target: m.target,
                 selected: tool == .smudge) { model.toolPressed(.smudge) }
            icon(PcIcons.erase, label: tr("Erase"), id: "pocket.erase", target: m.target,
                 selected: tool == .erase) { model.toolPressed(.erase) }
            icon(PcIcons.brushSet, label: tr("Brush Library"), id: "pocket.brushes", target: m.target,
                 selected: model.panel == .brushes) { model.toggle(.brushes) }
            icon(PcIcons.layers, label: tr("Layers"), id: "pocket.layers", target: m.target,
                 selected: model.panel == .layers) { model.toggle(.layers) }
            MiniTap(title: tr("Colors"), identifier: "pocket.colors", target: m.target,
                      selected: model.panel == .color,
                      value: MiniColorCode.text(model.colorRgb()), action: { model.toggle(.color) }) {
                Circle()
                    .fill(CanvasSpace.shared.color(model.colorRgb()))
                    .overlay(Circle().strokeBorder(Pc.barGlyph, lineWidth: 1.5))
                    .frame(width: 28, height: 28)
            }
        }
    }

    private func sliders(_ m: MiniControlMetrics, width: CGFloat) -> some View {
        HStack(spacing: 12) {
            MiniBrushSlider(model: model, size: true, target: m.target)
            MiniBrushSlider(model: model, size: false, target: m.target)
        }
        .frame(width: width)
    }

    @ViewBuilder private func bottom(_ m: MiniControlMetrics) -> some View {
        if m.compact {
            ScrollView(.horizontal) {
                HStack(spacing: 12) {
                    tools(m)
                    sliders(m, width: max(m.target * 5, 230))
                }
                .padding(.horizontal, 6)
                .frame(minWidth: m.width, alignment: .center)
            }
            .scrollIndicators(.hidden)
            .frame(width: m.width, height: m.dock)
            .background(Pc.bar, in: RoundedRectangle(cornerRadius: 13))
            .accessibilityIdentifier("pocket.toolDock")
        } else {
            VStack(spacing: 0) {
                sliders(m, width: max(1, m.width - 24))
                ScrollView(.horizontal) {
                    tools(m).frame(minWidth: m.width, alignment: .center)
                }
                .scrollIndicators(.hidden)
            }
            .frame(width: m.width, height: m.dock)
            .background(Pc.bar, in: RoundedRectangle(cornerRadius: 13))
            .accessibilityIdentifier("pocket.toolDock")
        }
    }

    var body: some View {
        let m = MiniControlMetrics(screen: screen, insets: insets)
        ZStack(alignment: .topLeading) {
            if !model.miniFullScreen {
                if model.barsHidden {
                    MiniTap(title: tr("Show the interface"), identifier: "pocket.show", target: m.target,
                              action: { model.toggleBars() }) {
                        Image(systemName: "arrow.up.left.and.arrow.down.right").font(.system(size: 21, weight: .medium))
                            .foregroundStyle(Pc.barGlyph)
                            .background(Pc.bar, in: RoundedRectangle(cornerRadius: 8))
                    }
                    .offset(x: insets.leading, y: insets.top)
                } else {
                    top(m).offset(x: insets.leading, y: insets.top)
                    if model.miniDockShown {
                        bottom(m).offset(x: insets.leading, y: max(insets.top, screen.height - insets.bottom - m.dock))
                    }
                }
            }
        }
        .frame(width: screen.width, height: screen.height, alignment: .topLeading)
    }
}

private struct MiniBrushSlider: View {
    let model: CanvasModel
    let size: Bool
    let target: CGFloat

    private var name: String { size ? tr("Size") : tr("Opacity") }
    private var value: Float { size ? model.size : model.opacity }
    private var percent: String { "\(sideSliderShownPercent(size: size, value: value))%" }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                Text(verbatim: name).lineLimit(1)
                Spacer(minLength: 0)
                Text(verbatim: percent).monospacedDigit().lineLimit(1)
            }
            .font(.caption)
            .foregroundStyle(Pc.barText)
            Slider(value: Binding(get: { value }, set: {
                if size { model.changeSize($0) } else { model.changeOpacity($0) }
            }), in: 0...1)
            .tint(Pc.accent)
            .frame(height: target)
            .accessibilityLabel(Text(verbatim: name))
            .accessibilityValue(Text(verbatim: percent))
            .accessibilityIdentifier(size ? "pocket.size" : "pocket.opacity")
        }
        .frame(maxWidth: .infinity)
    }
}

private enum MiniColorCode {
    static func text(_ rgb: UInt32) -> String { String(format: "#%06X", rgb & 0xFF_FFFF) }

    static func parse(_ text: String) -> UInt32? {
        var code = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if code.hasPrefix("#") { code.removeFirst() }
        let hexadecimal = CharacterSet(charactersIn: "0123456789ABCDEFabcdef")
        guard code.utf8.count == 6, code.unicodeScalars.allSatisfy({ hexadecimal.contains($0) }) else { return nil }
        return UInt32(code, radix: 16)
    }
}

/// Bottom sheet with touch-sized common tools. The full original panels remain available
/// through More; they use the same model, and are bounded, scrollable and never squeezed
/// below readable/touchable size to force the iPad width into a phone.
struct MiniPanelHost: View {
    let model: CanvasModel
    let screen: CGSize
    let insets: EdgeInsets

    private var panelID: Int {
        switch model.panel {
        case .none: 0
        case .brushes: 1
        case .layers: 2
        case .color: 3
        case .actions: 4
        case .adjustments: 5
        }
    }

    var body: some View {
        let m = MiniControlMetrics(screen: screen, insets: insets)
        let place = m.panel(dockShown: model.miniDockShown)
        ZStack(alignment: .topLeading) {
            if model.panel != .none && !model.barsHidden && !model.miniFullScreen {
                MiniPanelContent(model: model, width: max(1, m.width - 8), height: place.height, target: m.target)
                    .id(panelID)
                    .offset(x: insets.leading + 4, y: max(insets.top, screen.height - place.bottom - place.height))
            }
        }
        .frame(width: screen.width, height: screen.height, alignment: .topLeading)
    }
}

private struct MiniPanelContent: View {
    let model: CanvasModel
    let width: CGFloat
    let height: CGFloat
    let target: CGFloat
    @State private var full = false

    private var title: String {
        switch model.panel {
        case .none: ""
        case .brushes: tr("Brush Library")
        case .layers: model.backgroundPick == nil ? tr("Layers") : tr("Colors")
        case .color: tr("Colors")
        case .actions: tr("Actions")
        case .adjustments: tr("Adjustments")
        }
    }

    private var common: Bool {
        model.panel == .brushes || model.panel == .color ||
            (model.panel == .layers && model.backgroundPick == nil)
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                Text(verbatim: title).font(.headline).foregroundStyle(Pc.panelTitle).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if common {
                    Button { full.toggle() } label: {
                        Text(full ? tr("Back") : tr("More"))
                            .font(.subheadline.weight(.medium))
                            .frame(minWidth: target, minHeight: target)
                            .contentShape(Rectangle())
                    }
                    .accessibilityIdentifier("pocket.panel.more")
                }
                Button { model.closePanels() } label: {
                    Text(tr("Done")).font(.subheadline.weight(.semibold))
                        .frame(minWidth: target, minHeight: target)
                        .contentShape(Rectangle())
                }
                .accessibilityIdentifier("pocket.panel.done")
            }
            .padding(.horizontal, 12)
            .frame(height: target + 4)
            Divider()
            let bodyHeight = max(1, height - target - 5)
            if full || !common {
                legacy(height: bodyHeight)
            } else {
                switch model.panel {
                case .brushes: MiniBrushRows(model: model, target: target)
                case .layers: MiniLayerRows(model: model, target: target)
                case .color: MiniColorRows(model: model, target: target)
                default: EmptyView()
                }
            }
        }
        .tint(Pc.accent)
        .frame(width: width, height: height, alignment: .top)
        .background(Pc.panel, in: RoundedRectangle(cornerRadius: 16))
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .accessibilityIdentifier("pocket.panel")
    }

    /// Legacy views have known measured widths. Pan them when a narrow phone cannot fit
    /// their original size rather than scaling their targets below 44 points.
    private func legacy(height: CGFloat) -> some View {
        let panelWidth: CGFloat = {
            switch model.panel {
            case .brushes: brushLibraryWidth
            case .layers: model.backgroundPick == nil ? layersPanelWidth : colorPanelWidth
            case .color: colorPanelWidth
            case .actions: actionsPanelWidth
            case .adjustments: adjustmentsPanelWidth
            case .none: width
            }
        }()
        let h = max(height, 260)
        return ScrollView([.horizontal, .vertical]) {
            Group {
                switch model.panel {
                case .brushes:
                    BrushLibrary(model: model, arrowX: panelWidth / 2, origin: .zero,
                                 screen: CGSize(width: panelWidth, height: h + 25))
                        .frame(height: h)
                case .layers:
                    if let held = model.backgroundPick {
                        ColorPanel(model: model, arrowX: panelWidth / 2, screenHeight: h + Pc.barHeight, background: held)
                    } else {
                        LayersPanel(model: model, arrowX: panelWidth / 2, maxHeight: h)
                    }
                case .color:
                    ColorPanel(model: model, arrowX: panelWidth / 2, screenHeight: h + Pc.barHeight)
                case .actions:
                    ActionsPanel(model: model, arrowX: panelWidth / 2, maxHeight: h)
                case .adjustments:
                    AdjustmentsPanel(model: model, arrowX: panelWidth / 2).frame(maxHeight: h, alignment: .top)
                case .none: EmptyView()
                }
            }
            .frame(width: panelWidth, height: h, alignment: .top)
            .frame(minWidth: width, alignment: .top)
        }
        .scrollDismissesKeyboard(.interactively)
        .frame(height: height)
        .accessibilityIdentifier("pocket.panel.advanced")
    }
}

private struct MiniBrushRows: View {
    let model: CanvasModel
    let target: CGFloat

    private var rows: [BrushInfo] {
        if model.shownSet == CanvasModel.recentSet {
            return model.recentBrushes.compactMap { r in
                // Reject stale indices if this library changed while the Recent list was shown.
                guard model.brushSets.indices.contains(Int(r.set)) else { return nil }
                let brushes = model.brushSets[Int(r.set)].brushes
                guard brushes.indices.contains(Int(r.index)) else { return nil }
                let brush = brushes[Int(r.index)]
                return r.id == brush.id ? brush : nil
            }
        }
        guard model.brushSets.indices.contains(model.shownSet) else { return [] }
        return model.brushSets[model.shownSet].brushes
    }

    var body: some View {
        VStack(spacing: 4) {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    let recent = model.shownSet == CanvasModel.recentSet
                    Button { model.showSet(CanvasModel.recentSet) } label: {
                        Text(tr("Recent")).frame(minWidth: target, minHeight: target)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(recent ? Pc.accent : Pc.panelGlyph)
                    .accessibilityAddTraits(recent ? .isSelected : [])
                    .accessibilityIdentifier("pocket.set.recent")
                    ForEach(model.brushSets, id: \.id) { set in
                        let selected = model.brushSets.indices.contains(model.shownSet)
                            && model.brushSets[model.shownSet].id == set.id
                        Button {
                            if let i = model.brushSets.firstIndex(where: { $0.id == set.id }) {
                                model.showSet(i)
                            }
                        } label: {
                            HStack(spacing: 4) {
                                PcIconView(model.setIcon(set), size: 18, color: Pc.panelGlyph)
                                Text(verbatim: set.name).lineLimit(1)
                            }
                            .frame(minWidth: target, minHeight: target)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(selected ? Pc.accent : Pc.panelGlyph)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                        .accessibilityIdentifier("pocket.set.\(set.id)")
                    }
                }
                .padding(.horizontal, 8)
            }
            .scrollIndicators(.hidden)
            .frame(height: target + 8)
            ScrollView {
                LazyVStack(spacing: 4) {
                    ForEach(rows, id: \.id) { brush in
                        let selected = model.currentBrush?.id == brush.id
                        Button {
                            model.chooseBrush(brush)
                        } label: {
                            HStack(spacing: 8) {
                                Text(verbatim: brush.name).foregroundStyle(Pc.text).lineLimit(2)
                                Spacer(minLength: 4)
                                if let image = model.previews[CanvasModel.brushKey(brush)] {
                                    Image(uiImage: image).resizable().scaledToFit().frame(width: 108, height: 38)
                                }
                                if selected {
                                    Image(systemName: "checkmark").foregroundStyle(Pc.accent)
                                }
                            }
                            .padding(.horizontal, 10)
                            .frame(minHeight: target + 10)
                            .background(selected ? Pc.accent.opacity(0.14) : Pc.bar.opacity(0.5),
                                        in: RoundedRectangle(cornerRadius: 8))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                        .accessibilityIdentifier("pocket.brush.\(brush.id)")
                        .onAppear { model.loadPreview(brush) }
                    }
                }
                .padding(.horizontal, 8)
            }
            .scrollDismissesKeyboard(.interactively)
            HStack {
                Button { model.newBrush() } label: {
                    Label(tr("Create new brush"), systemImage: "plus").frame(minHeight: target)
                }
                Spacer()
                Text(verbatim: model.currentBrush?.name ?? "").foregroundStyle(Pc.textDim).lineLimit(1)
                    .accessibilityIdentifier("pocket.currentBrush")
            }
            .padding(.horizontal, 10)
        }
    }
}

private struct MiniLayerRows: View {
    let model: CanvasModel
    let target: CGFloat

    var body: some View {
        VStack(spacing: 4) {
            HStack {
                Button { model.addLayer() } label: {
                    Label(tr("New layer"), systemImage: "plus").frame(minHeight: target)
                }
                .accessibilityIdentifier("pocket.layers.add")
                Spacer()
                Text(verbatim: "\(model.layers.count)").foregroundStyle(Pc.textDim).monospacedDigit() // i18n: literal (numeric count)
                    .accessibilityIdentifier("pocket.layers.count")
                MiniTap(title: tr("Background"), identifier: "pocket.layers.background", target: target,
                          selected: model.background.visible, action: { model.toggleBackground() }) {
                    Image(systemName: model.background.visible ? "checkerboard.rectangle" : "eye.slash")
                        .foregroundStyle(Pc.panelGlyph)
                }
            }
            .padding(.horizontal, 10)
            if let layer = model.layers.first(where: { $0.current }) {
                MiniLayerOpacity(model: model, layerID: layer.id, target: target).id(layer.id)
                    .padding(.horizontal, 12)
            }
            ScrollView {
                LazyVStack(spacing: 4) {
                    ForEach(model.layers.filter { !model.hidden($0) }, id: \.id) { layer in
                        HStack(spacing: 2) {
                            if layer.kind == .group {
                                MiniTap(title: layer.collapsed ? tr("Expand") : tr("Collapse"), identifier: "pocket.layer.group.\(layer.id)",
                                          target: target, value: layer.name, action: { model.toggleCollapsed(layer) }) {
                                    Image(systemName: layer.collapsed ? "chevron.right" : "chevron.down").foregroundStyle(Pc.panelGlyph)
                                }
                            }
                            Button { model.selectLayer(layer.id) } label: {
                                HStack(spacing: 8) {
                                    if let image = model.thumbnails[layer.id] {
                                        Image(uiImage: image).resizable().scaledToFit().frame(width: 34, height: 34)
                                    } else {
                                        Image(systemName: layer.kind == .group ? "folder" : "square")
                                            .foregroundStyle(Pc.panelGlyph).frame(width: 34, height: 34)
                                    }
                                    Text(verbatim: layer.name).lineLimit(2).foregroundStyle(Pc.text)
                                    Spacer(minLength: 0)
                                }
                                .padding(.leading, CGFloat(min(layer.depth, 3)) * 5)
                                .frame(minHeight: target, alignment: .leading)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(layer.current ? .isSelected : [])
                            .accessibilityIdentifier("pocket.layer.\(layer.id)")
                            MiniTap(title: layer.visible ? tr("Hide") : tr("Show"),
                                      identifier: "pocket.layer.visibility.\(layer.id)", target: target,
                                      selected: layer.visible, value: layer.name, action: { model.toggleVisible(layer) }) {
                                Image(systemName: layer.visible && !layer.soloedOut ? "eye" : "eye.slash")
                                    .foregroundStyle(Pc.panelGlyph)
                            }
                            MiniTap(title: layer.locked ? tr("Unlock") : tr("Lock"), identifier: "pocket.layer.lock.\(layer.id)",
                                      target: target, selected: layer.locked, value: layer.name, action: { model.toggleLocked(layer) }) {
                                Image(systemName: layer.locked ? "lock" : "lock.open").foregroundStyle(Pc.panelGlyph)
                            }
                        }
                        .padding(.horizontal, 4)
                        .background(layer.current ? Pc.accent.opacity(0.16) : Pc.bar.opacity(0.5),
                                    in: RoundedRectangle(cornerRadius: 8))
                    }
                }
                .padding(.horizontal, 8)
            }
        }
    }
}

/// Keep the exact layer ID throughout the drag. Closing or switching the sheet ends
/// the same pending opacity edit, rather than committing it to a newly current layer.
private struct MiniLayerOpacity: View {
    let model: CanvasModel
    let layerID: UInt64
    let target: CGFloat
    @State private var chosenAtStart: [UInt64]? = nil
    @State private var last: Float? = nil

    private var layer: LayerInfo? { model.layers.first { $0.id == layerID } }
    private var value: Float { layer?.opacity ?? 1 }
    private var chosen: [UInt64] { model.layers.filter { $0.current || $0.picked }.map(\.id) }

    private func finish() {
        let start = chosenAtStart
        let previous = last
        chosenAtStart = nil
        last = nil
        // A selection change (or undo/delete) can already have settled the edit. Do
        // not re-issue opacity against another selection after the original drag.
        if let start, let previous, let layer, layer.current, !layer.locked,
           start == chosen, abs(value - previous) < 0.0001 {
            model.setLayerOpacity(layer, value, done: true)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(tr("Opacity"))
                Spacer()
                Text(verbatim: "\(Int((value * 100).rounded()))%").monospacedDigit() // i18n: literal (numeric percent)
            }
            .font(.caption)
            .foregroundStyle(Pc.textDim)
            Slider(value: Binding(get: { value }, set: { v in
                if let layer, layer.current, !layer.locked {
                    if chosenAtStart == nil { chosenAtStart = chosen }
                    guard chosenAtStart == chosen else { return }
                    last = v
                    model.setLayerOpacity(layer, v, done: false)
                }
            }), in: 0...1, onEditingChanged: { down in if !down { finish() } })
            .tint(Pc.accent)
            .frame(height: target)
            .disabled(layer == nil || layer?.locked == true)
            .accessibilityLabel(Text(verbatim: tr("Layer opacity")))
            .accessibilityIdentifier("pocket.layers.opacity")
        }
        .onDisappear { finish() }
    }
}

private struct MiniColorRows: View {
    let model: CanvasModel
    let target: CGFloat
    @State private var hex = ""
    @FocusState private var hexFocused: Bool

    private func channel(_ label: String, id: String, value: Float, set: @escaping (Float) -> Void) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(verbatim: label)
                Spacer()
                Text(verbatim: "\(Int((value * 100).rounded()))%").monospacedDigit() // i18n: literal (numeric percent)
            }
            .font(.caption)
            .foregroundStyle(Pc.textDim)
            Slider(value: Binding(get: { value }, set: set), in: 0...1)
                .tint(Pc.accent)
                .frame(height: target)
                .accessibilityLabel(Text(verbatim: label))
                .accessibilityIdentifier(id)
        }
    }

    private func applyHex() {
        guard let rgb = MiniColorCode.parse(hex) else { return }
        model.setRgb(rgb)
        hex = MiniColorCode.text(model.colorRgb())
        hexFocused = false
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    RoundedRectangle(cornerRadius: 8).fill(CanvasSpace.shared.color(model.colorRgb()))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Pc.panelGlyph, lineWidth: 1))
                        .frame(height: target)
                        .accessibilityLabel(Text(verbatim: MiniColorCode.text(model.colorRgb())))
                    MiniTap(title: tr("Swap the colours"), identifier: "pocket.colors.swap", target: target, action: { model.swapColors() }) {
                        RoundedRectangle(cornerRadius: 8).fill(CanvasSpace.shared.color(model.secondaryRgb))
                            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Pc.panelGlyph, lineWidth: 1))
                            .frame(width: 28, height: 28)
                    }
                    Button { model.previousColor() } label: {
                        Text(tr("Previous color")).frame(minWidth: target, minHeight: target)
                            .contentShape(Rectangle())
                    }
                }
                HStack {
                    TextField(tr("Hexadecimal"), text: $hex)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                        .keyboardType(.asciiCapable)
                        .submitLabel(.done)
                        .focused($hexFocused)
                        .textFieldStyle(.roundedBorder)
                        .frame(minHeight: target)
                        .onSubmit { applyHex() }
                        .accessibilityIdentifier("pocket.colors.hex")
                    Button { applyHex() } label: {
                        Text(tr("Apply")).frame(minWidth: target, minHeight: target)
                            .contentShape(Rectangle())
                    }
                    .disabled(MiniColorCode.parse(hex) == nil)
                        .accessibilityIdentifier("pocket.colors.apply")
                }
                // Keep the same canvas HSV numbers and profile-aware swatch renderer.
                // UIKit's generic sRGB colour picker must not silently reinterpret them.
                channel(tr("Hue"), id: "pocket.colors.hue", value: model.hue) {
                    model.setColor(hue: $0, saturation: model.saturation, brightness: model.brightness)
                }
                channel(tr("Saturation"), id: "pocket.colors.saturation", value: model.saturation) {
                    model.setColor(hue: model.hue, saturation: $0, brightness: model.brightness)
                }
                channel(tr("Brightness"), id: "pocket.colors.brightness", value: model.brightness) {
                    model.setColor(hue: model.hue, saturation: model.saturation, brightness: $0)
                }
                if model.palettes.indices.contains(model.defaultPalette) {
                    let palette = model.palettes[model.defaultPalette]
                    Text(verbatim: palette.name).font(.subheadline.weight(.medium)).foregroundStyle(Pc.panelTitle)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: target), spacing: 4)], spacing: 4) {
                        ForEach(palette.colors.indices, id: \.self) { i in
                            if let rgb = palette.colors[i] {
                                Button { model.setRgb(rgb) } label: {
                                    RoundedRectangle(cornerRadius: 5).fill(CanvasSpace.shared.color(rgb))
                                        .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(Pc.panelGlyph.opacity(0.5)))
                                        .frame(height: target)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel(Text(verbatim: MiniColorCode.text(rgb)))
                                .accessibilityIdentifier("pocket.colors.swatch.\(i)")
                            }
                        }
                    }
                }
            }
            .padding(12)
        }
        .scrollDismissesKeyboard(.interactively)
        .onAppear {
            model.refreshPalettes()
            hex = MiniColorCode.text(model.colorRgb())
        }
        .onChange(of: model.colorRgb()) { _, rgb in
            if !hexFocused { hex = MiniColorCode.text(rgb) }
        }
    }
}
