import SwiftUI

/// All coordinates are logical Interface points. CanvasScreen's owner converts safe-area
/// insets from physical points when Interface has scaled its layout.
struct PocketPluginRoom {
    let rect: CGRect
    let cardWidth: CGFloat

    init(screen: CGSize, insets: EdgeInsets) {
        func sane(_ v: CGFloat) -> CGFloat { v.isFinite ? max(v, 0) : 0 }
        let x = sane(insets.leading) + 8
        let y = sane(insets.top) + 8
        let wide = max(0, sane(screen.width) - x - sane(insets.trailing) - 8)
        let tall = max(0, sane(screen.height) - y - sane(insets.bottom) - 8)
        rect = CGRect(x: x, y: y, width: wide, height: tall)
        cardWidth = min(wide, 560)
    }

    /// A short card leaves the artwork reachable, landscape can use the whole room.
    func rows(expanded: Bool) -> CGSize {
        let tall = expanded || rect.height < 360 ? rect.height : min(rect.height, max(220, rect.height * 0.55))
        return CGSize(width: cardWidth, height: tall)
    }

    /// Drawn/WebPanelView use these exact content points for their native backing views.
    static func hitTarget(scale: CGFloat) -> CGFloat {
        guard scale.isFinite, scale > 0 else { return 44 }
        return max(44, 44 / scale)
    }

    static func contentSize(asked: CGSize, room: CGSize, headerHeight: CGFloat = 52) -> CGSize {
        func fit(_ requested: CGFloat, _ available: CGFloat) -> CGFloat {
            let real = requested.isFinite ? requested : 1
            return max(1, min(real, available))
        }
        // 10pt padding on all sides, 52pt header. Keep title and close reachable even
        // when the plugin asks for a tiny picture.
        return CGSize(width: fit(asked.width, room.width - 20), height: fit(asked.height, room.height - headerHeight - 20))
    }
}

/// One presentation of the existing plugin owner on the phone. It does not instantiate a
/// second Plugins store, dispatch app commands itself, or change Restricted mode/import consent.
/// Cards only intercept their bounds, so arranging reference pictures on the canvas still works.
struct PocketPluginPresentation: View {
    let model: CanvasModel
    let screen: CGSize
    let insets: EdgeInsets
    @State private var expanded = false

    private var plugins: PluginsModel { .shared }

    var body: some View {
        let room = PocketPluginRoom(screen: screen, insets: insets)
        let hit = PocketPluginRoom.hitTarget(scale: Interface.shared.scale)
        ZStack(alignment: .topLeading) {
            if room.rect.width >= 100 && room.rect.height >= 100 {
                if let panel = plugins.panel {
                    if panel.ring, let scale = pocketPluginRingScale(panel.rows, room: room.rect.size, hit: hit) {
                        PluginRingView(model: model, panel: panel, screen: room.rect.size,
                                       pocketOrigin: room.rect.origin, pocketScale: scale, pocketHit: hit)
                            .offset(x: room.rect.minX, y: room.rect.minY)
                    } else {
                        card(room) {
                            PluginPanelView(model: model, panel: panel,
                                            pocketRoom: room.rows(expanded: expanded),
                                            pocketExpanded: expanded,
                                            togglePocketExpansion: room.rect.height >= 360 ? { expanded.toggle() } : nil,
                                            pocketHit: hit)
                        }
                    }
                } else if let drawn = plugins.drawn {
                    card(room) {
                        DrawnPanelView(model: model, panel: drawn, screen: screen,
                                       pocketRoom: CGSize(width: room.cardWidth, height: room.rect.height),
                                       pocketHit: hit)
                            .id([drawn.plugin, drawn.id])
                    }
                } else if let web = plugins.web {
                    card(room) {
                        WebPanelView(model: model, panel: web, screen: screen,
                                     pocketRoom: CGSize(width: room.cardWidth, height: room.rect.height),
                                     pocketHit: hit)
                    }
                }
                if let ask = plugins.colouring {
                    // Keep the existing plugin colour owner, not the canvas colour selector.
                    // Unlike a swatch-anchored iPad popover this scrolls in a short landscape room.
                    Color.clear
                        .contentShape(Rectangle())
                        .onTapGesture { plugins.colouring = nil }
                    card(room) {
                        VStack(spacing: 0) {
                            HStack {
                                Spacer()
                                Button(tr("Done")) { plugins.colouring = nil }
                                    .foregroundStyle(Pc.accent)
                                    .frame(minWidth: hit, minHeight: hit)
                                    .padding(.trailing, 12)
                            }
                            ScrollView([.horizontal, .vertical]) {
                                CompactColors(c: ask.pick, arrowX: 0, screen: screen, side: .none,
                                              harmonyKind: model.harmonyKind, before: ask.before)
                            }
                            .frame(maxHeight: max(1, room.rect.height - hit))
                        }
                        .frame(width: min(room.cardWidth, compactColorsWidth + 24))
                        .background(Pc.popoverSolid)
                        .clipShape(RoundedRectangle(cornerRadius: Pc.popoverCorner))
                    }
                }
            } else if plugins.panel != nil || plugins.drawn != nil || plugins.web != nil || plugins.colouring != nil {
                // A plugin may request an extreme Interface scale. Never strand its close action.
                Button(tr("Done")) {
                    plugins.colouring = nil
                    model.closePluginPanel()
                }
                .foregroundStyle(Pc.accent)
                .frame(minWidth: hit, minHeight: hit)
                .padding(8)
                .background(Pc.popoverSolid)
                .frame(width: screen.width, height: screen.height, alignment: .center)
            }
        }
        .frame(width: screen.width, height: screen.height, alignment: .topLeading)
        .onChange(of: plugins.panel == nil) { _, closed in
            if closed { expanded = false }
        }
    }

    private func card<Content: View>(_ room: PocketPluginRoom, @ViewBuilder content: () -> Content) -> some View {
        content()
            .contentShape(Rectangle())
            .onTapGesture {}
            .frame(width: room.rect.width, height: room.rect.height, alignment: .bottom)
            .offset(x: room.rect.minX, y: room.rect.minY)
    }
}
