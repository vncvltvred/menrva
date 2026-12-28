import SwiftUI

private let studioBar = Color(argb: 0xFF26_292A)
private let studioTitle = Color(argb: 0xFFD8_D8D8)
private let pillFill = Color(argb: 0xFF1D_2021)
private let pillEdge = Color(argb: 0xFF3B_3E3F)
private let pillLit = Color(argb: 0xFF47_4747)
private let pillInk = Color(argb: 0xFFC1_C1C1)
private let doneBlue = Color(argb: 0xFF01_90FF)
private let popoverFill = Color(argb: 0xFF28_2A2D)
private let groupFill = Color(argb: 0xFF23_2528)
private let rowLine = Color(argb: 0xFF2C_2E31)
private let labelInk = Color(argb: 0xFFB7_B7B7)
private let dimInk = Color(argb: 0xFF8A_8D8E)
private let settingsFill = Color(argb: 0xFF29_292B)
private let settingsGroup = Color(argb: 0xFF22_2427)
private let barHeight: CGFloat = 85
/// How bright the light can be taken: Min to Max on the exposure slider.
private let mostExposure: Float = 5
/// How far a touch goes before it is a drag, not a tap.
private let touchSlop: CGFloat = 8
/// The native title, three slider rows, two action rows and their padding.
private let settingsWidth: CGFloat = 280
private let settingsHeight: CGFloat = 45 + (3 * 56 + 10) + (2 * 44 + 1 + 10) + 20

/// The bounded frame includes the arrow; the body is the actual scroll viewport.
struct LightingSettingsPlacement {
    let frame: CGRect
    let above: Bool
    let arrowX: CGFloat

    var bodyHeight: CGFloat { frame.height - Pc.arrowHeight }
    var needsScroll: Bool { bodyHeight < settingsHeight }

    init?(screen: CGSize, at: CGPoint, reach: CGFloat) {
        guard screen.width.isFinite, screen.height.isFinite, at.x.isFinite, at.y.isFinite, reach.isFinite else { return nil }
        guard screen.width >= 104, screen.height >= barHeight + 20 + 44 + Pc.arrowHeight else { return nil }
        let room = CGRect(x: 12, y: barHeight + 8, width: screen.width - 24, height: screen.height - barHeight - 20)
        let full = settingsHeight + Pc.arrowHeight
        let aboveTip = min(max(at.y - max(reach, 0), room.minY), room.maxY)
        let belowTip = min(max(at.y + max(reach, 0), room.minY), room.maxY)
        let aboveRoom = aboveTip - room.minY
        let belowRoom = room.maxY - belowTip
        above = aboveRoom >= full || (belowRoom < full && aboveRoom > belowRoom)
        // When neither side can fit an action comfortably, allow a bounded
        // overlap with the light rather than making the action unreachable.
        let minimum = min(120 + Pc.arrowHeight, room.height)
        let height = min(max(above ? aboveRoom : belowRoom, minimum), full)
        let width = min(settingsWidth, room.width)
        let left = min(max(at.x - width / 2, room.minX), room.maxX - width)
        let top = min(max(above ? aboveTip - height : belowTip, room.minY), room.maxY - height)
        frame = CGRect(x: left, y: top, width: width, height: height)
        let margin = min(28, width / 2)
        arrowX = min(max(at.x - left, margin), width - margin)
    }
}

/// The hue bar's colours, evenly spaced along it (as the lights take them).
private let lightHueStops: [UInt32] = [0xFFFF_0000, 0xFFFF_6E00, 0xFFFF_DC00, 0xFF35_FF00, 0xFF00_FFEC, 0xFF00_34FF, 0xFFAA_00FF, 0xFFFF_0000]
private let saturationStart: UInt32 = 0xFF80_8080

/// A colour's red, green and blue, 0...1.
private func channels(_ argb: UInt32) -> [Float] {
    [16, 8, 0].map { Float((argb >> UInt32($0)) & 0xFF) / 255 }
}

private func mix(_ a: [Float], _ b: [Float], _ t: Float) -> [Float] {
    zip(a, b).map { $0 + ($1 - $0) * t }
}

private func color(_ c: [Float]) -> Color {
    Color(.sRGB, red: Double(c[0]), green: Double(c[1]), blue: Double(c[2]))
}

/// The hue bar's colour at `t` along it (0 to 1).
private func hueColor(_ t: Float) -> [Float] {
    let at = min(max(t, 0), 1) * Float(lightHueStops.count - 1)
    let i = min(Int(at), lightHueStops.count - 2)
    return mix(channels(lightHueStops[i]), channels(lightHueStops[i + 1]), at - Float(i))
}

/// A share as the light's sliders show it: None, a percentage, or Max.
private func level(_ v: Float) -> String {
    v <= 0 ? tr("None") : v >= 1 ? tr("Max") : "\(Int((v * 100).rounded()))%"
}

/// The view's drag translation is relative to the original touch (points).
/// Retain the strict Manhattan click slop, but when it is crossed, send the
/// whole unsent translation and then only increments. Pinch/cancellation
/// suppresses this exact grab until another gesture begins.
struct LightingStudioDrag {
    private let slop: CGFloat
    private var last = CGSize.zero
    private var travelled: CGFloat = 0
    private var suppressed: Bool

    init(slop: CGFloat, suppressed: Bool = false) {
        self.slop = slop
        self.suppressed = suppressed
    }

    var tap: Bool { !suppressed && travelled <= slop }

    mutating func suppress() {
        suppressed = true
    }

    mutating func advance(_ at: CGSize) -> CGSize? {
        guard !suppressed else { return nil }
        let moved = CGSize(width: at.width - last.width, height: at.height - last.height)
        last = at
        let before = travelled
        travelled += abs(moved.width) + abs(moved.height)
        guard travelled > slop else { return nil }
        let due = before <= slop ? at : moved
        return due == .zero ? nil : due
    }
}

/// A settings presentation keeps the exact press object, not a newer
/// grab at the same former row. A retired callback cannot close a new menu.
struct LightingStudioLightMenu<Grab: AnyObject> {
    private(set) var current: Grab?

    mutating func show(_ grab: Grab, isCurrent: (Grab) -> Bool) {
        if isCurrent(grab) { current = grab }
    }

    func owns(_ grab: Grab) -> Bool {
        current === grab
    }

    mutating func dismiss(_ grab: Grab?) {
        if current === grab { current = nil }
    }

    mutating func dismiss() {
        current = nil
    }
}

/// The Lighting Studio over a model: its bar (Cancel, Add Light, Environment and Done), the model
/// on its floor among its lights, seen through the studio's camera, which a finger takes round the
/// model and two fingers nearer; a light's cube is dragged across the view, and tapped, its
/// settings show. The Environment popover: whether the environment shows, the exposure, and which
/// environment lights the model.
struct LightingStudio: View {
    let model: CanvasModel
    let screen: CGSize

    @State private var environmentOpen = false
    @State private var lightMenu = LightingStudioLightMenu<StudioLightGrab>()
    // the touch on the view: the light it grabbed, how far it has gone, and whether it only closes
    // what was open
    @State private var touching = false
    @State private var grabbed: StudioLightGrab?
    @State private var dragPath = LightingStudioDrag(slop: touchSlop)
    @State private var closing = false
    @State private var pinch: CGFloat?
    @GestureState private var dragActive = false
    @GestureState private var magnifying = false

    private var scene: ModelScene { model.scene }

    private func moveDrag(_ translation: CGSize) {
        if pinch != nil || magnifying {
            dragPath.suppress()
        }
        guard !closing, let moved = dragPath.advance(translation) else { return }
        if let grabbed {
            // A retired grabbed light must never become camera movement.
            if !scene.moveLight(grabbed, by: moved) { dragPath.suppress() }
        } else {
            scene.studioTurn(by: moved)
        }
    }

    private func clearDrag() {
        touching = false
        grabbed = nil
        closing = false
    }

    private var view: some View {
        Color.clear
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .updating($dragActive) { _, active, _ in active = true }
                    .onChanged { drag in
                        if !touching {
                            touching = true
                            dragPath = LightingStudioDrag(slop: touchSlop, suppressed: pinch != nil || magnifying)
                            // a touch with a popover open only closes it
                            let closingLight = lightMenu.current.map(scene.lightGrabCurrent) ?? false
                            closing = environmentOpen || closingLight
                            environmentOpen = false
                            lightMenu.dismiss()
                            grabbed = closing ? nil : scene.lightAt(drag.startLocation)
                        }
                        moveDrag(drag.translation)
                    }
                    .onEnded { drag in
                        guard touching else { return }
                        // The last delta can arrive on the ended gesture itself.
                        moveDrag(drag.translation)
                        if !closing, let grabbed, dragPath.tap {
                            lightMenu.show(grabbed, isCurrent: scene.lightGrabCurrent)
                        }
                        clearDrag()
                    }
            )
            .simultaneousGesture(
                // two fingers: nearer or farther, never a tap
                MagnifyGesture()
                    .updating($magnifying) { _, active, _ in active = true }
                    .onChanged { value in
                        dragPath.suppress()
                        if let pinch, pinch > 0 {
                            scene.studioZoom(value.magnification / pinch)
                        }
                        pinch = value.magnification
                    }
                    .onEnded { _ in pinch = nil }
            )
            // GestureState also resets if SwiftUI cancels a touch instead of ending it.
            // Do not let that touch open a light or own another drag.
            .onChange(of: dragActive) { _, active in
                if !active { clearDrag() }
            }
            .onChange(of: magnifying) { _, active in
                if !active { pinch = nil }
            }
    }

    private func pill(_ label: String, width: CGFloat, lit: Bool, action: @escaping () -> Void) -> some View {
        Text(verbatim: label)
            .font(.system(size: 17))
            .foregroundStyle(pillInk)
            .lineLimit(1)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Capsule().fill(lit ? pillLit : Color.clear))
            .padding(2)
            .frame(width: width, height: 43)
            .contentShape(Capsule())
            .onTapGesture(perform: action)
    }

    private var bar: some View {
        ZStack(alignment: .topLeading) {
            studioBar
                .contentShape(Rectangle())
                .onTapGesture { environmentOpen = false }
            Text(verbatim: tr("Lighting Studio"))
                .font(.system(size: 20, weight: .bold))
                .foregroundStyle(studioTitle)
                .lineLimit(1)
                .accessibilityIdentifier("lighting.studio.title")
                .accessibilityValue(Text(verbatim: "\(scene.lights.count)")) // i18n: literal (numeric accessibility count)
                .offset(x: 32, y: 27)
            HStack(spacing: 13) {
                HStack(spacing: 0) {
                    pill(tr("Cancel"), width: 73, lit: false) { scene.closeStudio(keep: false) }
                    pill(tr("Add Light"), width: 92, lit: false) {
                        environmentOpen = false
                        lightMenu.dismiss()
                        scene.addLight()
                    }
                    pill(tr("Environment"), width: 113, lit: environmentOpen) { environmentOpen.toggle() }
                }
                .frame(height: 43)
                .background(Capsule().fill(pillFill))
                .overlay(Capsule().strokeBorder(pillEdge, lineWidth: 1))
                .clipShape(Capsule())
                PcIconView(PcIcons.doneTick, size: 40, color: .white)
                    .frame(width: 44, height: 45)
                    .background(Capsule().fill(doneBlue))
                    .contentShape(Capsule())
                    .onTapGesture { scene.closeStudio(keep: true) }
            }
            .padding(.top, 21)
            .padding(.trailing, 20)
            .frame(width: screen.width, alignment: .trailing)
        }
        .frame(width: screen.width, height: barHeight)
    }

    var body: some View {
        ZStack(alignment: .topLeading) {
            view
            bar
            if environmentOpen {
                EnvironmentPopover(scene: scene)
                    .frame(maxHeight: max(screen.height - barHeight - 12, 0), alignment: .top)
                    .fixedSize(horizontal: true, vertical: false)
                    .offset(x: screen.width - 350 - 12, y: barHeight)
            }
            if let grab = lightMenu.current {
                if let settings = scene.lightSettings(grab) {
                    lightSettings(grab, light: settings.light, at: settings.at, reach: settings.reach)
                } else {
                    Color.clear.frame(width: 0, height: 0)
                        .allowsHitTesting(false)
                        .onAppear { lightMenu.dismiss(grab) }
                        .id(ObjectIdentifier(grab))
                }
            }
        }
        .frame(width: screen.width, height: screen.height, alignment: .topLeading)
    }

    /// Light Settings, pointing at the light from above it (below it when there's no room).
    @ViewBuilder private func lightSettings(_ grab: StudioLightGrab, light: ModelLight, at: CGPoint, reach: CGFloat) -> some View {
        if let placement = LightingSettingsPlacement(screen: screen, at: at, reach: reach) {
            LightSettings(
                light: light, width: placement.frame.width,
                onChange: { changed in
                    if lightMenu.owns(grab), !scene.changeLight(grab, changed) { lightMenu.dismiss(grab) }
                },
                onDelete: { if lightMenu.owns(grab) { scene.deleteLight(grab) } },
                onDuplicate: { if lightMenu.owns(grab) { scene.duplicateLight(grab) } },
                onDone: { lightMenu.dismiss(grab) }
            )
            .modifier(SettingsPopover(placement: placement))
            .id(ObjectIdentifier(grab))
            .offset(x: placement.frame.minX, y: placement.frame.minY)
        }
    }
}

/// Light Settings' arrow, body and the actual clipped action viewport share one placement.
private struct SettingsPopover: ViewModifier {
    let placement: LightingSettingsPlacement

    func body(content: Content) -> some View {
        let corner = min(Pc.popoverCorner, min(placement.frame.width / 2, placement.bodyHeight / 2))
        return Popover(width: placement.frame.width, arrowX: placement.arrowX, fill: settingsFill,
                       corner: corner, side: placement.above ? .bottom : .top) {
            if placement.needsScroll {
                ScrollView(.vertical) {
                    content.fixedSize(horizontal: false, vertical: true)
                }
                .frame(width: placement.frame.width, height: placement.bodyHeight)
                .clipped()
                .contentShape(Rectangle())
                .accessibilityIdentifier("lighting.settings.scroll")
            } else {
                content.frame(width: placement.frame.width, height: placement.bodyHeight, alignment: .topLeading)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {}
    }
}

/// A light's hue, how much of that colour it has, how strong it is; Delete and Duplicate.
private struct LightSettings: View {
    let light: ModelLight
    let width: CGFloat
    let onChange: (ModelLight) -> Void
    let onDelete: () -> Void
    let onDuplicate: () -> Void
    let onDone: () -> Void

    private func with(hue: Float? = nil, saturation: Float? = nil, intensity: Float? = nil) -> ModelLight {
        ModelLight(
            x: light.x, y: light.y, z: light.z, hue: hue ?? light.hue,
            saturation: saturation ?? light.saturation, intensity: intensity ?? light.intensity
        )
    }

    private func row(_ label: String, id: String, action: @escaping () -> Void) -> some View {
        Button {
            action()
            onDone()
        } label: {
            Text(verbatim: label)
                .font(.system(size: 17))
                .foregroundStyle(labelInk)
                .lineLimit(1)
                .padding(.leading, 16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .frame(height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }

    var body: some View {
        let hue = hueColor(light.hue)
        let h = CanvasModel.hsv(hue[0], hue[1], hue[2]).0
        let degrees = light.hue >= 1 ? 360 : Int((h * 360).rounded())
        let grey = channels(saturationStart)
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: tr("Light Settings"))
                .font(.system(size: 24, weight: .bold))
                .foregroundStyle(Pc.panelTitle)
                .lineLimit(1)
                .frame(height: 40)
                .padding(.leading, 16)
                .padding(.top, 5)
            VStack(spacing: 0) {
                VStack(spacing: 0) {
                    LightSlider(
                        label: tr("Hue"), value: light.saturation <= 0 ? tr("None") : "\(degrees)°", share: light.hue,
                        track: LinearGradient(colors: lightHueStops.map { Color(argb: $0) }, startPoint: .leading, endPoint: .trailing),
                        knob: color(hue)
                    ) { onChange(with(hue: $0)) }
                    LightSlider(
                        label: tr("Saturation"), value: level(light.saturation), share: light.saturation,
                        track: LinearGradient(colors: [color(grey), color(hue)], startPoint: .leading, endPoint: .trailing),
                        knob: color(mix(grey, hue, light.saturation))
                    ) { onChange(with(saturation: $0)) }
                    LightSlider(
                        label: tr("Intensity"), value: level(light.intensity), share: light.intensity,
                        track: LinearGradient(colors: [.black, .white], startPoint: .leading, endPoint: .trailing),
                        knob: color([light.intensity, light.intensity, light.intensity])
                    ) { onChange(with(intensity: $0)) }
                }
                .padding(.vertical, 5)
                .background(RoundedRectangle(cornerRadius: 14, style: .circular).fill(settingsGroup))
                VStack(spacing: 0) {
                    row(tr("Delete"), id: "lighting.settings.delete", action: onDelete)
                    rowLine.frame(height: 1)
                    row(tr("Duplicate"), id: "lighting.settings.duplicate", action: onDuplicate)
                }
                .background(RoundedRectangle(cornerRadius: 14, style: .circular).fill(settingsGroup))
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .circular))
                .padding(.top, 10)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 10)
        }
        .frame(width: width, alignment: .leading)
    }
}

/// One of a light's settings, 56 tall: its name and value over a thin track, whose capsule knob
/// takes the track's colour where it is. Dragged by as far as the finger goes.
private struct LightSlider: View {
    let label: String
    let value: String
    let share: Float
    let track: LinearGradient
    let knob: Color
    let onChange: (Float) -> Void

    @State private var from: Float?

    var body: some View {
        ZStack(alignment: .topLeading) {
            HStack(spacing: 0) {
                Text(verbatim: label).foregroundStyle(dimInk)
                Spacer(minLength: 0)
                Text(verbatim: value).foregroundStyle(Color.white)
            }
            .font(.system(size: 17))
            .lineLimit(1)
            .padding(.horizontal, 16)
            .padding(.top, 6)
            GeometryReader { place in
                let w = place.size.width
                let ends = min(18.5, w / 3)
                let trackEnds = min(14, w / 3)
                let x = ends + (w - 2 * ends) * CGFloat(min(max(share, 0), 1))
                ZStack(alignment: .leading) {
                    Capsule().fill(track).frame(width: max(w - 2 * trackEnds, 0), height: 3).offset(x: trackEnds)
                    Capsule().fill(knob).frame(width: 16, height: 10).offset(x: x - 8)
                }
                .frame(width: w, height: 24, alignment: .leading)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { drag in
                            let start = from ?? share
                            from = start
                            onChange(min(max(start + Float(drag.translation.width / max(w - 2 * ends, 1)), 0), 1))
                        }
                        .onEnded { _ in from = nil }
                )
            }
            .frame(height: 24)
            .offset(y: 32)
        }
        .frame(height: 56, alignment: .topLeading)
    }
}

/// The Environment popover: Show Environment, Exposure, and the environments, the one lighting the
/// model blue.
private struct EnvironmentPopover: View {
    let scene: ModelScene

    var body: some View {
        Popover(width: 350, arrowX: 0, fill: popoverFill, side: .none) {
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: tr("Environment"))
                    .font(.system(size: 24, weight: .bold))
                    .foregroundStyle(Pc.panelTitle)
                    .lineLimit(1)
                    .frame(height: 40)
                    .padding(.leading, 26)
                    .padding(.top, 8)
                VStack(spacing: 0) {
                    HStack(spacing: 0) {
                        Text(verbatim: tr("Show Environment"))
                            .font(.system(size: 17))
                            .foregroundStyle(labelInk)
                            .lineLimit(1)
                        Spacer(minLength: 0)
                        PcSwitch(on: scene.environmentShown)
                    }
                    .padding(.leading, 16)
                    .padding(.trailing, 8)
                    .frame(height: 44)
                    .background(RoundedRectangle(cornerRadius: 14, style: .circular).fill(groupFill))
                    .contentShape(Rectangle())
                    .onTapGesture { scene.setEnvironmentShown(!scene.environmentShown) }
                    ExposureSlider(value: scene.exposure) { scene.setExposure($0) }
                        .padding(.top, 10)
                    ScrollView {
                        VStack(spacing: 0) {
                            ForEach(Array(modelEnvironments.enumerated()), id: \.offset) { i, env in
                                if i > 0 {
                                    rowLine.frame(height: 1)
                                }
                                let chosen = env.asset == scene.environment
                                HStack(spacing: 0) {
                                    Text(verbatim: env.label)
                                        .font(.system(size: 16))
                                        .foregroundStyle(chosen ? Color.white : labelInk)
                                        .lineLimit(1)
                                    Spacer(minLength: 0)
                                    PcIconView(env.icon, size: 20, color: .white)
                                }
                                .padding(.leading, 11)
                                .padding(.trailing, 16)
                                .frame(height: 44)
                                .background(chosen ? Pc.accent : Color.clear)
                                .contentShape(Rectangle())
                                .onTapGesture {
                                    if !chosen {
                                        scene.chooseEnvironment(env.asset)
                                    }
                                }
                            }
                        }
                    }
                    .scrollIndicators(.hidden)
                    // as tall as the list, and less where the window has less room
                    .frame(maxHeight: CGFloat(modelEnvironments.count) * 45 - 1)
                    .background(groupFill)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .circular))
                    .padding(.top, 12)
                }
                .padding(.horizontal, 10)
                .padding(.top, 13)
                .padding(.bottom, 12)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {}
    }
}

/// Exposure, from Min (none) to Max (5 times): its value on the right and a black-to-white track
/// whose knob is filled with the grey the exposure makes (white from 100% up). Dragging moves it
/// by as far as the finger goes.
private struct ExposureSlider: View {
    let value: Float
    let onChange: (Float) -> Void

    @State private var from: Float?

    var body: some View {
        let shown = value <= 0 ? tr("Min") : value >= mostExposure ? tr("Max") : "\(Int((value * 100).rounded()))%"
        let grey = Double(min(max(value, 0), 1))
        ZStack(alignment: .topLeading) {
            HStack(spacing: 0) {
                Text(verbatim: tr("Exposure")).foregroundStyle(dimInk)
                Spacer(minLength: 0)
                Text(verbatim: shown).foregroundStyle(Color.white)
            }
            .font(.system(size: 17))
            .lineLimit(1)
            .padding(.horizontal, 16)
            .padding(.top, 19)
            GeometryReader { place in
                let w = place.size.width
                let x = 18.5 + (w - 37) * CGFloat(min(max(value / mostExposure, 0), 1))
                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(LinearGradient(colors: [.black, .white], startPoint: .leading, endPoint: .trailing))
                        .frame(width: max(w - 32, 0), height: 2)
                        .offset(x: 16)
                    Capsule()
                        .fill(Color(.sRGB, red: grey, green: grey, blue: grey))
                        .frame(width: 16, height: 9)
                        .offset(x: x - 8)
                }
                .frame(width: w, height: 30, alignment: .leading)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { drag in
                            let start = from ?? value
                            from = start
                            let moved = Float(drag.translation.width / max(w - 37, 1)) * mostExposure
                            onChange(min(max(start + moved, 0), mostExposure))
                        }
                        .onEnded { _ in from = nil }
                )
            }
            .frame(height: 30)
            .offset(y: 84 - 13 - 30)
        }
        .frame(height: 84, alignment: .topLeading)
        .background(RoundedRectangle(cornerRadius: 14, style: .circular).fill(groupFill))
    }
}

/// While a picture is being placed on a model: the box round it, kept up with its place on the
/// window, and a bar to flip it, turn it, put it back, and keep it or take it away. A touch on the
/// picture moves it and two fingers on it scale and turn it; off it, a finger turns the model.
struct ModelPictureOverlay: View {
    let model: CanvasModel

    var body: some View {
        let scene = model.scene
        ZStack(alignment: .bottom) {
            TimelineView(.animation) { _ in
                let corners = scene.pictureCorners()
                Canvas { context, _ in
                    guard corners.count > 1 else { return }
                    var path = Path()
                    path.addLines(corners)
                    path.closeSubpath()
                    context.stroke(path, with: .color(Color.black.opacity(0.5)), lineWidth: 4)
                    context.stroke(path, with: .color(.white), lineWidth: 2)
                    for c in corners {
                        context.fill(Path(ellipseIn: CGRect(x: c.x - 6, y: c.y - 6, width: 12, height: 12)), with: .color(.white))
                    }
                }
            }
            .allowsHitTesting(false)
            HStack(spacing: 2) {
                ToolbarButton(icon: PcIcons.flipHorizontal, label: tr("Flip Horizontal"), width: 88, iconSize: 50) {
                    scene.flipPicture(horizontal: true)
                }
                ToolbarButton(icon: PcIcons.flipVertical, label: tr("Flip Vertical"), width: 88, iconSize: 50) {
                    scene.flipPicture(horizontal: false)
                }
                ToolbarButton(icon: PcIcons.rotate45, label: tr("Rotate 45°"), width: 88, iconSize: 44) { scene.turnPicture() }
                ToolbarButton(icon: PcIcons.transformReset, label: tr("Reset"), width: 88, iconSize: 44) { scene.resetPicture() }
                ToolbarButton(icon: PcIcons.cross, label: tr("Cancel"), width: 88, iconSize: 28) { scene.endPicture(keep: false) }
                ToolbarButton(icon: PcIcons.tick, label: tr("Done"), width: 88, iconSize: 28) { scene.endPicture(keep: true) }
            }
            .padding(.horizontal, 8)
            .background(RoundedRectangle(cornerRadius: 12, style: .circular).fill(Pc.panel))
            .padding(.bottom, 24)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
