import SwiftUI
import UIKit

/// An environment the Lighting Studio lists: its name, its panorama (a file in the app's
/// environments folder) and its picture.
struct ModelEnvironment {
    let label: String
    let asset: String
    let icon: PcIcon
}

/// The environments to light a model by, as the Lighting Studio lists them.
let modelEnvironments = [
    ModelEnvironment(label: tr("Studio"), asset: "studio", icon: PcIcons.envStudio),
    ModelEnvironment(label: tr("Coast"), asset: "coast", icon: PcIcons.envCoast),
    ModelEnvironment(label: tr("Auditorium"), asset: "auditorium", icon: PcIcons.envAuditorium),
    ModelEnvironment(label: tr("City"), asset: "city", icon: PcIcons.envCity),
    ModelEnvironment(label: tr("Nightlife"), asset: "nightlife", icon: PcIcons.envNightlife),
    ModelEnvironment(label: tr("Portside"), asset: "portside", icon: PcIcons.envPortside),
    ModelEnvironment(label: tr("Industrial"), asset: "industrial", icon: PcIcons.envIndustrial),
    ModelEnvironment(label: tr("Sunrise"), asset: "sunrise", icon: PcIcons.envSunrise),
    ModelEnvironment(label: tr("Beach"), asset: "beach", icon: PcIcons.envBeach),
    ModelEnvironment(label: tr("Mountain"), asset: "mountain", icon: PcIcons.envMountain),
    ModelEnvironment(label: tr("Daytime"), asset: "daytime", icon: PcIcons.envDaytime),
]

/// The environment a model is lit by unless another is chosen.
let defaultModelEnvironment = "mountain"

/// A model's turntable: its frame rate, and its sizes (720p, 1080p, 4K, Square).
let turntableFps = 30
let turntableSizes: [(width: Int, height: Int)] = [(1280, 720), (1920, 1080), (3840, 2160), (1080, 1080)]

/// The side the pictures of a model's meshes and channels are read at, in pixels.
private let modelThumbSide: UInt32 = 192

/// One request for the material tray in the current texture-set visit. Even returning
/// to the same part and layer cannot make an older request current again.
final class MaterialThumbnailOwner {
    final class Request {
        let session: AnyObject
        let part: Int
        let layer: UInt64

        init(session: AnyObject, part: Int, layer: UInt64) {
            self.session = session
            self.part = part
            self.layer = layer
        }
    }

    private var requested: Request?

    func begin(session: AnyObject, part: Int, layer: UInt64) -> Request {
        let request = Request(session: session, part: part, layer: layer)
        requested = request
        return request
    }

    func revoke() {
        requested = nil
    }

    func accepts(_ request: Request, session: AnyObject, part: Int, layer: UInt64?) -> Bool {
        requested === request && request.session === session && request.part == part && request.layer == layer
    }
}

/// The model an artwork paints on, if it is one: its texture sets and meshes, the channel painted,
/// how it is lit, and a picture being placed on it. The core keeps all of it with the artwork;
/// this reads it for the interface and changes it through the core.
@Observable
final class ModelScene {
    private unowned let model: CanvasModel

    /// The artwork paints on a model: a finger turns it.
    private(set) var open = false
    /// The model's texture sets (by material), and the one painted on: its layers show.
    private(set) var textureSets: [String] = []
    private(set) var textureSet = 0
    /// The texture set painted on shows flat, as a canvas, in place of the model.
    private(set) var flat = false
    /// Strokes on the model reach every surface under them, not only the nearest.
    private(set) var paintThrough = false
    /// The model's meshes, each in its texture set; which is open in the layers panel; which are
    /// hidden, locked and picked (the picked alone take strokes; none: the whole texture set).
    private(set) var submeshes: [SubmeshInfo] = []
    private(set) var openSubmesh: Int?
    private(set) var hiddenMeshes: [Bool] = []
    private(set) var lockedMeshes: [Bool] = []
    private(set) var activeMeshes: [Int] = []
    private(set) var meshThumbnails: [Int: UIImage] = [:]
    @ObservationIgnored private let meshThumbnailOwner = SubmeshThumbnailOwner<UIImage>()
    @ObservationIgnored private var meshThumbnailVisit: SubmeshThumbnailOwner<UIImage>.Visit?
    /// The channel painted: 0 its colour, 1 roughness, 2 metalness.
    private(set) var channel = 0
    /// A channel's tile is chosen (blue, the layer's row not): painting goes to that channel of the
    /// current layer.
    private(set) var tileChosen = false
    /// Each channel's own colour (hue, saturation, brightness), kept while another is painted.
    @ObservationIgnored private var channelColors: [[Float]?] = [nil, nil, nil]
    /// The layer whose channels show under its row in the layers panel, if one's do; their pictures
    /// by "channel-layer".
    private(set) var trayFor: UInt64?
    private(set) var channelThumbnails: [String: UIImage] = [:]
    @ObservationIgnored private let materialThumbnailOwner = MaterialThumbnailOwner()

    /// The Lighting Studio is open over the model.
    private(set) var studioOpen = false
    /// The environment the model is lit by, how bright, and whether it shows behind it.
    private(set) var environment = defaultModelEnvironment
    private(set) var exposure: Float = 1
    private(set) var environmentShown = true
    /// The lights the model is lit by, as the studio shows them.
    private(set) var lights: [ModelLight] = []
    /// The lighting as the studio found it, put back by Cancel.
    @ObservationIgnored private var kept: (environment: String, exposure: Float, shown: Bool, lights: [ModelLight])?

    /// A picture is being placed on the model.
    private(set) var placing = false
    /// What a model newly opened warns of, while its dialog shows.
    var warnings: [String] = []
    /// The model's turntable being set up to share, its settings and its size.
    var animatedExport: AnimatedFormat?
    var turntable = Turntable(swing: false, seconds: 2, zoom: 0.5, ease: 1, environment: true)
    var turntableSize = 0

    init(model: CanvasModel) {
        self.model = model
    }

    private var session: CanvasSession { model.session }

    /// The model shows (not its texture flat): what lands on the canvas lands on it.
    var shown: Bool { open && !flat }

    /// Reads the model as the artwork opened with it: its sets, meshes, channel and lighting.
    func start() {
        let info = session.modelInfo()
        open = info != nil
        if open {
            model.resetLayerThumbnails()
        }
        textureSets = info?.textureSets ?? []
        textureSet = Int(session.textureSet())
        flat = session.modelFlat()
        paintThrough = session.paintThrough()
        submeshes = info?.submeshes ?? []
        readMeshes()
        openSubmesh = nil
        resetMeshThumbnails(recovery: session.reopenedAfterLoss())
        session.setSelectionXRay(on: AppSettings.shared.selectionXRay)
        warnings = session.takeModelWarnings().map { modelWarningName(warning: $0) }
        channel = Int(session.modelChannel())
        tileChosen = false
        channelColors = [nil, nil, nil]
        closeTray()
        exposure = session.modelExposure()
        environmentShown = session.modelEnvironmentShown()
        lights = session.modelLights()
        studioOpen = false
        // lit by the environment it was last lit by, else the default
        guard open else { return }
        let last = session.modelEnvironment()
        chooseEnvironment(modelEnvironments.contains { $0.asset == last } ? last ?? defaultModelEnvironment : defaultModelEnvironment)
    }

    // MARK: showing it

    func setFlat(_ on: Bool) {
        session.setModelFlat(on: on)
        flat = session.modelFlat()
        model.refreshView()
    }

    func setPaintThrough(_ on: Bool) {
        session.setPaintThrough(on: on)
        paintThrough = session.paintThrough()
    }

    /// Whether a selection drawn on the model reaches every surface under it, kept between artworks.
    func toggleXRay() {
        let on = !AppSettings.shared.selectionXRay
        AppSettings.shared.selectionXRay = on
        session.setSelectionXRay(on: on)
    }

    // MARK: meshes and texture sets

    /// Opens mesh `index` in the layers panel (its texture set's layers under it), or closes it.
    func openMesh(_ index: Int) {
        if openSubmesh == index {
            openSubmesh = nil
            return
        }
        guard submeshes.indices.contains(index) else { return }
        openSubmesh = index
        chooseTextureSet(Int(submeshes[index].textureSet))
        session.pickSubmesh(index: UInt32(index))
        readMeshes()
    }

    /// Hides mesh `index` (or shows it again), saying which.
    func toggleHidden(_ index: Int) {
        let hide = hiddenMeshes.indices.contains(index) ? !hiddenMeshes[index] : true
        session.setSubmeshHidden(index: UInt32(index), hidden: hide)
        readMeshes()
        model.showDone(hide ? tr("Hide Submesh") : tr("Show Submesh"))
    }

    /// Locks mesh `index` (or unlocks it), saying which.
    func toggleLocked(_ index: Int) {
        let lock = lockedMeshes.indices.contains(index) ? !lockedMeshes[index] : true
        session.setSubmeshLocked(index: UInt32(index), locked: lock)
        readMeshes()
        model.showDone(lock ? tr("Lock mesh") : tr("Unlock mesh"))
    }

    /// Adds mesh `index` to those picked, or takes it away; meshes picked share a texture set.
    func pickMore(_ index: Int) {
        if session.pickMoreSubmeshes(index: UInt32(index)) {
            readMeshes()
        } else {
            model.showNotice(tr("Those meshes aren't in the same texture set"), warning: true)
        }
    }

    /// What is hidden, locked and picked, as the core has it (after undo and redo too).
    func readMeshes() {
        hiddenMeshes = session.submeshesHidden()
        lockedMeshes = session.submeshesLocked()
        activeMeshes = session.activeSubmeshes().map { Int($0) }
    }

    /// Layer Select at window pixel (`x`, `y`) on the model: the mesh there is picked and opened.
    func pickAt(x: Float, y: Float) {
        guard let said = session.pickSubmeshAt(x: x, y: y) else { return }
        readMeshes()
        openSubmesh = activeMeshes.first
        followTextureSet()
        if !follow() {
            model.refresh()
        }
        model.showNotice(said)
    }

    /// Paints on texture set `index` from now on: the layers become its layers.
    func chooseTextureSet(_ index: Int) {
        guard index != textureSet, textureSets.indices.contains(index) else { return }
        // a texture set is opened on its colour, no tile chosen
        chooseChannel(0)
        session.chooseTextureSet(index: UInt32(index))
        tileChosen = session.channelTileChosen()
        followTextureSet()
        model.refresh()
        model.refreshThumbnails()
    }

    /// Retire queued and collected mesh thumbnails when the native scene is replaced or left.
    /// The already-entered native read retains its slot until it actually returns.
    func stopMeshThumbnails() {
        meshThumbnailOwner.revoke()
        meshThumbnailVisit = nil
        meshThumbnails = [:]
    }

    func resetMeshThumbnails(recovery: UInt64, verifyCatalog: Bool = false) {
        stopMeshThumbnails()
        guard open, !submeshes.isEmpty else { return }
        let session = session
        // A reopened scene may not have the catalog currently shown by the panel. Do not draw
        // into unrelated row indices if the actual native catalog no longer matches.
        if verifyCatalog, session.modelInfo()?.submeshes != submeshes { return }
        meshThumbnailVisit = meshThumbnailOwner.beginVisit(session: session, rows: submeshes, recovery: recovery)
    }

    /// Draws each mesh's picture again, one native read at a time. Later refreshes coalesce.
    func refreshMeshThumbnails() {
        guard open, let visit = meshThumbnailVisit, visit.rows == submeshes else { return }
        let model = model
        guard !model.canvasInfoLeaving, visit.session === model.session,
              visit.recovery == model.session.reopenedAfterLoss() else { return }
        guard meshThumbnailOwner.offer(visit) else { return }
        readNextMeshThumbnail(model: model)
    }

    private func readNextMeshThumbnail(model: CanvasModel) {
        let session = model.session
        guard open, !model.canvasInfoLeaving, model.scene === self, let visit = meshThumbnailVisit,
              let read = meshThumbnailOwner.take(visit: visit, session: session, recovery: session.reopenedAfterLoss()) else { return }
        DispatchQueue.global(qos: .userInitiated).async { [weak self, weak model] in
            let image: UIImage?
            if self != nil, model != nil {
                let t = session.submeshThumbnail(index: UInt32(read.index), side: modelThumbSide)
                image = t.flatMap { CanvasModel.image($0) }
            } else {
                image = nil
            }
            DispatchQueue.main.async { [weak self, weak model] in
                guard let self else { return }
                guard let model else {
                    _ = self.meshThumbnailOwner.finish(read, image: nil, visit: nil, session: nil, recovery: nil)
                    self.stopMeshThumbnails()
                    return
                }
                guard model.session === session, model.scene === self, self.open,
                      !model.canvasInfoLeaving, let visit = self.meshThumbnailVisit else {
                    _ = self.meshThumbnailOwner.finish(read, image: nil, visit: nil, session: nil, recovery: nil)
                    return
                }
                if let pictures = self.meshThumbnailOwner.finish(
                    read, image: image, visit: visit, session: session, recovery: session.reopenedAfterLoss()
                ) {
                    self.meshThumbnails.merge(pictures) { _, new in new }
                }
                self.readNextMeshThumbnail(model: model)
            }
        }
    }

    /// The name a dialog about the meshes strokes are meant for gives them.
    var meantMeshName: String {
        session.meantMeshName() ?? ""
    }

    /// Whether deleting a layer takes it from several meshes (they share the texture set's layers).
    var layersShared: Bool {
        open && submeshes.filter { Int($0.textureSet) == textureSet }.count > 1
    }

    // MARK: channels

    /// Paints on `channel` of the texture set from now on (its layers stay the layers), with that
    /// channel's own colour: roughness and metalness start black.
    func chooseChannel(_ next: Int) {
        guard next != channel, (0 ... 2).contains(next) else { return }
        session.setModelChannel(channel: UInt32(next))
        follow()
    }

    /// Chooses a layer's channel tile: `next` painted from now on (an undo step).
    func chooseTile(_ next: Int, of l: LayerInfo) {
        guard (0 ... 2).contains(next) else { return }
        if !l.current {
            model.selectLayer(l.id)
        }
        session.chooseChannelTile(channel: UInt32(next))
        follow()
    }

    /// A layer's row tapped: the layer itself (its colour) is painted, no tile chosen (an undo step).
    func leaveTiles() {
        session.leaveChannelTiles()
        follow()
    }

    private func revokeChannelThumbnails() {
        materialThumbnailOwner.revoke()
        channelThumbnails.removeAll()
    }

    private func closeTray() {
        trayFor = nil
        revokeChannelThumbnails()
    }

    /// A mesh pick can also turn to a different texture set, not only its explicit chooser.
    func followTextureSet() {
        guard open else { return }
        let actual = Int(session.textureSet())
        guard actual != textureSet else { return }
        closeTray()
        model.resetLayerThumbnails()
        textureSet = actual
    }

    /// The row removed by a layer edit or recovery cannot keep a tray open.
    func followLayerRows() {
        if let id = trayFor, !model.layers.contains(where: { $0.id == id }) {
            closeTray()
        }
    }

    /// The same session can have its canvases replaced after a graphics failure.
    func resetMaterialThumbnails() {
        followTextureSet()
        revokeChannelThumbnails()
    }

    func refreshMaterialThumbnails() {
        if let id = trayFor, model.layersShown {
            refreshChannelThumbnails(id)
        }
    }

    /// Shows layer `id`'s channels under its row (or hides them), drawn afresh.
    func toggleTray(_ id: UInt64) {
        let opening = trayFor != id
        closeTray()
        if opening {
            trayFor = id
            refreshChannelThumbnails(id)
        }
    }

    /// Layer `l`'s content in `next` replaced by a picture, stretched over the texture.
    func replaceMap(_ l: LayerInfo, channel next: Int, with data: Data?) {
        guard let data, let image = GalleryModel.decode(data, p3: CanvasSpace.shared.p3)?.image else {
            model.showNotice(tr("This picture can't be opened."), warning: true)
            return
        }
        if session.replaceMaterialMap(id: l.id, channel: UInt32(next), image: image) {
            model.showDone(tr("Replace Material Map Content"))
        }
        follow()
        refreshChannelThumbnails(l.id)
        refreshMeshThumbnails()
        model.refresh()
        model.refreshThumbnails()
    }

    /// The channel and tile as the core has them now (a tile chosen, or its choice undone or
    /// redone), the channel's own colour shown.
    @discardableResult
    func follow() -> Bool {
        guard open else { return false }
        tileChosen = session.channelTileChosen()
        let now = Int(session.modelChannel())
        guard now != channel else { return false }
        if channelColors.indices.contains(channel) {
            channelColors[channel] = [model.hue, model.saturation, model.brightness]
        }
        model.resetLayerThumbnails()
        channel = now
        let kept = channelColors.indices.contains(now) ? channelColors[now] : nil
        // roughness and metalness start black
        if let c = kept ?? (now == 0 ? nil : [0, 0, 0]) {
            model.setColor(hue: c[0], saturation: c[1], brightness: c[2])
        }
        model.refresh()
        if !model.layersShown {
            model.refreshThumbnails()
        }
        return true
    }

    /// What undo or redo changed on the model: the meshes, the channel, and the pictures the
    /// layers panel shows of them.
    func followStep() {
        guard open else { return }
        follow()
        readMeshes()
        guard model.layersShown else { return }
        if let id = trayFor {
            refreshChannelThumbnails(id)
        }
        refreshMeshThumbnails()
    }

    private func refreshChannelThumbnails(_ id: UInt64) {
        guard open, trayFor == id, model.layers.contains(where: { $0.id == id }) else { return }
        let session = session
        let request = materialThumbnailOwner.begin(session: session, part: textureSet, layer: id)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var read: [String: UIImage] = [:]
            for c in 0 ..< 3 {
                if let t = session.mobileChannelLayerThumbnail(part: UInt32(request.part), channel: UInt32(c), id: id, maxSide: modelThumbSide),
                   let image = CanvasModel.image(t) {
                    read["\(c)-\(id)"] = image
                }
            }
            DispatchQueue.main.async {
                guard let self,
                      self.materialThumbnailOwner.accepts(request, session: self.session, part: self.textureSet, layer: self.trayFor),
                      self.model.layers.contains(where: { $0.id == id }) else { return }
                self.channelThumbnails.merge(read) { _, new in new }
            }
        }
    }

    func channelThumbnail(_ c: Int, _ id: UInt64) -> UIImage? {
        channelThumbnails["\(c)-\(id)"]
    }

    // MARK: the Lighting Studio

    func openStudio() {
        guard open, !flat else { return }
        model.closePanels()
        lights = session.modelLights()
        kept = (environment, exposure, environmentShown, lights)
        session.setLightingStudio(open: true)
        studioOpen = true
    }

    /// Leaves the studio, keeping what was changed or (`keep` false) putting the lighting back.
    func closeStudio(keep: Bool) {
        if !keep, let kept {
            if kept.environment != environment {
                chooseEnvironment(kept.environment)
            }
            setExposure(kept.exposure)
            setEnvironmentShown(kept.shown)
            session.setModelLights(lights: kept.lights)
            session.putBackLightTurn()
        }
        session.setLightingStudio(open: false)
        lights = session.modelLights()
        kept = nil
        studioOpen = false
    }

    /// Adds a light above the model; at the most there can be, says so instead.
    func addLight() {
        if !session.addModelLight() {
            model.showNotice(tr("A model can have four lights at most."))
        }
        lights = session.modelLights()
    }

    func duplicateLight(_ grab: StudioLightGrab) {
        guard studioOpen else { return }
        if session.duplicateStudioLightGrab(grab: grab) == false {
            model.showNotice(tr("A model can have four lights at most."))
        }
        lights = session.modelLights()
    }

    func deleteLight(_ grab: StudioLightGrab) {
        guard studioOpen else { return }
        _ = session.deleteStudioLightGrab(grab: grab)
        lights = session.modelLights()
    }

    /// Changes the exact selected light; false means the old grip has retired.
    func changeLight(_ grab: StudioLightGrab, _ light: ModelLight) -> Bool {
        guard studioOpen else { return false }
        let changed = session.changeStudioLightGrab(grab: grab, light: light)
        lights = session.modelLights()
        return changed
    }

    /// The exact light hit at window point `at`, not a reusable list index.
    func lightAt(_ at: CGPoint) -> StudioLightGrab? {
        guard studioOpen else { return nil }
        let p = model.pixels
        return session.studioLightGrabAt(x: Float(at.x * p), y: Float(at.y * p))
    }

    func lightGrabCurrent(_ grab: StudioLightGrab) -> Bool {
        studioOpen && session.studioLightGrabCurrent(grab: grab)
    }

    /// The light's settings and window geometry from the same live native snapshot.
    /// Observe lights so accepted edits refresh the visible controls.
    func lightSettings(_ grab: StudioLightGrab) -> (light: ModelLight, at: CGPoint, reach: CGFloat)? {
        guard studioOpen, !lights.isEmpty, let s = session.studioLightGrabSettings(grab: grab) else { return nil }
        let p = model.pixels
        return (s.light, CGPoint(x: CGFloat(s.x) / p, y: CGFloat(s.y) / p), CGFloat(s.reach) / p)
    }

    /// Drags the exact grabbed light by `by` points across the studio.
    func moveLight(_ grab: StudioLightGrab, by: CGSize) -> Bool {
        guard studioOpen else { return false }
        let p = model.pixels
        let moved = session.moveStudioLightGrab(grab: grab, dx: Float(by.width * p), dy: Float(by.height * p))
        lights = session.modelLights()
        return moved
    }

    /// A drag across the studio (points): its camera goes round the model and up or down.
    func studioTurn(by: CGSize) {
        let p = model.pixels
        session.studioTurn(dx: Float(by.width * p), dy: Float(by.height * p))
    }

    func studioZoom(_ scale: CGFloat) {
        session.studioZoom(scale: Float(scale))
    }

    /// Lights the model by the environment `name`, its panorama read off the main thread.
    func chooseEnvironment(_ name: String) {
        environment = name
        let session = session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let url = Bundle.main.url(forResource: name, withExtension: "hdr", subdirectory: "environments"),
                  let hdr = try? Data(contentsOf: url) else { return }
            DispatchQueue.main.async {
                guard let self, self.model.session === session, self.environment == name else { return }
                _ = session.setModelEnvironment(name: name, hdr: hdr)
            }
        }
    }

    func setExposure(_ value: Float) {
        session.setModelExposure(exposure: value)
        exposure = session.modelExposure()
    }

    func setEnvironmentShown(_ on: Bool) {
        session.setModelEnvironmentShown(shown: on)
        environmentShown = session.modelEnvironmentShown()
    }

    // MARK: a picture placed on the model

    /// Starts placing `image` (`straight` or premultiplied) on the shown model; no room for its
    /// layer is said.
    func beginPicture(_ image: ThumbnailImage, straight: Bool) {
        model.closePanels()
        if session.modelPictureBegin(image: image, straight: straight) {
            placing = true
        } else {
            model.noRoomForLayers()
        }
        model.refresh()
    }

    /// The picture's corners on the window, in points, clockwise from its top left.
    func pictureCorners() -> [CGPoint] {
        let p = model.pixels
        let flat = session.modelPictureBox() ?? []
        return stride(from: 0, to: flat.count - 1, by: 2).map { CGPoint(x: CGFloat(flat[$0]) / p, y: CGFloat(flat[$0 + 1]) / p) }
    }

    func flipPicture(horizontal: Bool) {
        session.modelPictureFlip(horizontal: horizontal)
    }

    /// Turns the picture being placed by an eighth of a turn.
    func turnPicture() {
        session.modelPictureMove(dx: 0, dy: 0, scale: 1, turn: .pi / 4)
    }

    func resetPicture() {
        session.modelPictureReset()
    }

    /// Ends placing the picture: it stays (`keep`) or goes, and its layer with it.
    func endPicture(keep: Bool) {
        session.modelPictureEnd(keep: keep)
        // Native Keep may refuse an unproved pose and leave placement open.
        placing = session.modelPictureBox() != nil
        model.refresh()
    }

    // MARK: sharing

    /// The turntable's picture size: video's 16:9 sizes across, or a square.
    var turntablePixels: (width: Int, height: Int) {
        turntableSizes.indices.contains(turntableSize) ? turntableSizes[turntableSize] : turntableSizes[0]
    }

    /// Share's turntable opens over everything, the panel fading away.
    func openAnimatedExport(_ format: AnimatedFormat) {
        model.fadePanels()
        withAnimation(Motion.studioIn) { animatedExport = format }
    }
}

/// What the core said went wrong (a `MobileError`'s reason after its "what was being done: "), if
/// it said.
func mobileErrorReason(_ error: Error) -> String? {
    guard let failed = error as? MobileError, case let .File(reason) = failed,
          let colon = reason.range(of: ": ") else { return nil }
    let after = String(reason[colon.upperBound...])
    return after.isEmpty ? nil : after
}
