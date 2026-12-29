import SwiftUI
import UIKit

/// Fingers tapped outside the text's box this quickly undo or redo, as on the canvas, moving no
/// further than this.
private let editTapSeconds = 0.3
private let editTapSlop: CGFloat = 10
/// Taps on the text count on from the last when they come this soon after it and this near it; one
/// held longer than `longestTap` is no tap.
private let tapsApart = 0.3
private let tapsReach: CGFloat = 100
private let longestTap = 0.5
import UniformTypeIdentifiers

private func themed(_ dark: UInt32, _ light: UInt32) -> Color {
    Color(argb: Look.shared.light ? light : dark)
}

private var sheetFill: Color { themed(0xFF53_5353, 0xFFF3_F6F7) }
private var sheetBar: Color { themed(0xFF4F_4F4F, 0xFFF3_F6F7) }
private var sheetCapsule: Color { themed(0xFF3E_3E3E, 0xFFFB_FBFB) }
private var cardFill: Color { themed(0xFF37_3737, 0xFFFA_FAFA) }
private var buttonFill: Color { themed(0xFF47_4747, 0xFFE6_E6E6) }
private var segmentTrack: Color { themed(0xFF64_6464, 0xFFE3_E3E3) }
private var capsuleInk: Color { themed(0xFFC5_C5C5, 0xFF56_5656) }
private var keyboardDisc: Color { themed(0xFF39_3939, 0xFFFB_FBFB) }
private var designTrack: Color { themed(0xFF5A_5A5A, 0xFFE3_E3E3) }
private var designTick: Color { themed(0xFF8A_8A8A, 0xFFC8_C8C8) }
private var sheetInk: Color { Look.shared.light ? .black : .white }
private let doneBlue = Color(argb: 0xFF01_90FF)
private let boxLine = Color(argb: 0xFF00_76FD)
private let boxLineArgb: UInt32 = 0xFF00_76FD
/// The box's outline and the dots on its sides (as measured, a lighter blue than the caret's).
private let boxOutline = Color(argb: 0xFF01_84FF)
/// A side's dot: how wide it is, and how near a finger takes it.
private let sideDot: CGFloat = 7.5
private let sideReach: CGFloat = 20
/// How near a finger takes a handle of the letters chosen, or the caret: half its target.
private let handleReach: CGFloat = 22
private let cardCorner: CGFloat = 22
/// Below this width the sheet shows its cards in three dedicated pages.
private let wideSheet: CGFloat = 900

/// Mirrors the Full Android inspector: compact by default, with a bounded expanded mode.
private func sheetTall(_ screen: CGSize, expanded: Bool) -> CGFloat {
    let width = screen.width
    let height = screen.height
    guard width.isFinite, height.isFinite, width > 0, height > 0 else { return 0 }
    let ceiling: CGFloat = width >= wideSheet ? 521 : 561
    let room = max(0, height - min(96, height * 0.28))
    let desired = expanded ? min(ceiling, height * 0.78) : min(340, height * 0.46)
    return min(max(desired, min(220, room)), room)
}

/// The size slider runs 1 to 2000 pixels, finer at the small end.
private func sliderToSize(_ v: Float) -> Float {
    1 + 1999 * v * v
}

private func sizeToSlider(_ size: Float) -> Float {
    min(max((size - 1) / 1999, 0), 1).squareRoot()
}

/// Text is laid out and drawn by the core; here are the fonts it is given: the bundled Inter, the
/// system's, and the imported ones kept in the app's files.
enum TextFonts {
    private static let ready = DispatchGroup()
    private static var prepared = false

    /// Gives the core its fonts off the main thread, once.
    static func prepare() {
        guard !prepared else { return }
        prepared = true
        ready.enter()
        DispatchQueue.global(qos: .utility).async {
            if let folder = Bundle.main.url(forResource: "fonts", withExtension: nil),
               let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil) {
                for file in files where file.pathExtension == "ttf" {
                    _ = addTextFontFile(path: file.path)
                }
            }
            // text names a generic family: Inter stands in unless the system has better
            setTextFamilyAlias(name: "sans-serif", family: "Inter")
            addSystemTextFonts()
            let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? URL(fileURLWithPath: NSTemporaryDirectory())
            let fonts = support.appendingPathComponent("fonts")
            try? FileManager.default.createDirectory(at: fonts, withIntermediateDirectories: true)
            setTextFontFolder(dir: fonts.path)
            ready.leave()
        }
    }

    /// Waits until the core has its fonts (text laid out before would show nothing).
    static func wait() {
        ready.wait()
    }
}

/// Text being edited: what the core is told, what the keyboard holds, and the style sheet.
@Observable
final class TextTool {
    @ObservationIgnored private unowned let model: CanvasModel

    /// The text as it stands; none when no text is being edited.
    private(set) var info: TextInfo?
    /// What the hidden field holds, and its selection (UTF-16 places).
    private(set) var field = ""
    private(set) var selection = NSRange(location: 0, length: 0)
    /// The style sheet is open over where the keyboard goes.
    private(set) var styleOpen = false
    /// The keyboard is wanted (a touch on the text asks for it).
    var keyboard = true
    /// How much of the window's foot the on-screen keyboard and the bar on it cover, in the window's
    /// own points; none while it floats or is split.
    var covered: CGFloat = 0
    /// The typefaces and styles on offer.
    private(set) var families: [TextTypeface] = []
    private(set) var styles: [String] = []
    /// The look the style sheet shows for the letters chosen (the first one's; underline and outline
    /// on only when all of them have it), or for what is typed next at the caret.
    private(set) var look: TextRunInfo?

    /// How the text's own space (where its box, caret and letters are laid out) lies on the canvas,
    /// as six numbers as the view's: a transform turned or scaled it, still text. The identity for
    /// text never turned.
    @ObservationIgnored private var matrix: [CGFloat] = [1, 0, 0, 1, 0, 0]

    /// The text as it was when the style sheet opened, for its Cancel.
    @ObservationIgnored private var beforeStyle: TextInfo?
    @ObservationIgnored private let queue = DispatchQueue(label: "text", qos: .userInitiated)
    @ObservationIgnored private let waiting = NSLock()
    @ObservationIgnored private var drawAsked = false

    init(model: CanvasModel) {
        self.model = model
    }

    private func start(_ next: TextInfo, keyboard wanted: Bool = true) {
        keyboard = wanted
        let m = model.session.editingText().map { model.session.textMatrix(id: $0).map { CGFloat($0) } } ?? []
        matrix = m.count == 6 ? m : [1, 0, 0, 1, 0, 0]
        if info == nil {
            // (the last edit's keyboard went after its field did)
            covered = 0
        }
        info = next
        field = next.text
        selection = NSRange(location: 0, length: (next.text as NSString).length)
        styleOpen = false
        TextFonts.wait()
        families = textTypefaces()
        styles = textStyles()
        refreshLook()
        render()
        model.refresh()
        // its box is drawn through the view
        model.refreshView()
    }

    /// New text in the middle of the canvas, all of it selected for typing over: a medium sans, sized
    /// and placed as new text looks on screen (above the keyboard, about a quarter of the way down).
    func add() {
        model.closePanels()
        let c = model.colorRgb()
        let base = TextInfo(
            text: tr("Text"), font: "sans-serif", style: "Medium", size: 0, kerning: 0, tracking: 0, leading: 0, baseline: 0,
            opacity: 1, align: .center, underline: false, outline: false, vertical: false, allCaps: false,
            r: Float((c >> 16) & 255) / 255, g: Float((c >> 8) & 255) / 255, b: Float(c & 255) / 255,
            x: 0, y: 0, width: 0, runs: []
        )
        let centre = model.screenCentre
        let placed = model.session.newTextPlaced(
            base: base, width: Float(centre.x * 2), height: Float(centre.y * 2), density: Float(model.pixels)
        )
        guard model.session.textBegin(id: nil, info: placed) != nil else {
            model.noRoomForLayers()
            return
        }
        start(placed)
    }

    /// Edits a text layer's text again.
    func edit(_ l: LayerInfo) {
        guard let text = model.session.layerText(id: l.id) else { return }
        model.closePanels()
        guard model.session.textBegin(id: l.id, info: text) != nil else { return }
        start(text)
    }

    /// Text layer `id` back in its box, selected but with the keyboard away (undo and redo of it).
    func resume(_ id: UInt64) -> Bool {
        guard let text = model.session.layerText(id: id), model.session.textBegin(id: id, info: text) != nil else { return false }
        start(text, keyboard: false)
        return true
    }

    /// The keyboard changed what the field holds.
    func fieldChanged(_ text: String, selection next: NSRange) {
        let before = (field, selection)
        field = text
        selection = next
        // what was typed is found against where the letters chosen were; then where they now are
        if text != info?.text {
            change { $0.text = text }
        }
        if text != before.0 || next != before.1 {
            chooseInCore()
        }
    }

    func selectionChanged(_ next: NSRange) {
        guard next != selection else { return }
        selection = next
        chooseInCore()
    }

    /// The letters chosen in the field as the core counts them (not UTF-16): first and last.
    private var chosen: (start: UInt32, end: UInt32) {
        // kept within the field (a range with no place, NSNotFound, would overflow the sum and
        // the conversions and stop the app)
        let units = (field as NSString).length
        let start = min(max(selection.location, 0), units)
        let end = start + min(max(selection.length, 0), units - start)
        return (
            textIndexFromUtf16(text: field, utf16: UInt32(clamping: start)),
            textIndexFromUtf16(text: field, utf16: UInt32(clamping: end))
        )
    }

    /// The core told where the letters chosen are: what is typed next goes there, in the look there.
    private func chooseInCore() {
        let (start, end) = chosen
        model.session.textSelect(start: start, end: end)
        refreshLook()
    }

    private func refreshLook() {
        let (start, end) = chosen
        look = model.session.textLook(start: start, end: end)
    }

    /// The look the style sheet shows: the letters chosen's, else the text's own.
    func shownLook(_ info: TextInfo) -> TextRunInfo {
        look ?? TextRunInfo(
            len: 0, font: info.font, style: info.style, size: info.size, kerning: info.kerning, tracking: info.tracking,
            baseline: info.baseline, opacity: info.opacity, underline: info.underline, outline: info.outline,
            r: info.r, g: info.g, b: info.b
        )
    }

    /// The look of the letters chosen changed by `change` (theirs alone); with only a caret, the
    /// look of what is typed there next.
    func restyle(_ change: TextStyleChange) {
        let (start, end) = chosen
        guard let now = model.session.textRestyle(start: start, end: end, change: change) else { return }
        info = now
        render()
        refreshLook()
    }

    /// The colour chosen while editing: the core gave it to the letters chosen (and what is typed
    /// next), so the text is read and drawn again.
    func colourChosen() {
        guard info != nil, let id = model.session.editingText(), let now = model.session.layerText(id: id) else { return }
        if now != info {
            info = now
            render()
        }
        refreshLook()
    }

    func change(_ apply: (inout TextInfo) -> Void) {
        guard var next = info else { return }
        apply(&next)
        info = model.session.setText(info: next) ?? next
        render()
        refreshLook()
    }

    /// Draws the text into its layer off the main thread (only where it was and now reaches), those
    /// asked for while one draws passed over for the latest.
    private func render() {
        guard info != nil else { return }
        let first = waiting.withLock {
            let first = !self.drawAsked
            self.drawAsked = true
            return first
        }
        guard first else { return }
        let session = model.session
        queue.async { [weak self] in
            guard let self else { return }
            self.waiting.withLock { self.drawAsked = false }
            TextFonts.wait()
            _ = session.drawTextIntoLayer()
        }
    }

    /// Ends editing text: `keep` makes it one undo step, otherwise it goes back.
    func end(keep: Bool) {
        guard info != nil else { return }
        info = nil
        styleOpen = false
        let session = model.session
        // the last drawing lands first
        queue.async { [weak self] in
            session.textEnd(keep: keep)
            DispatchQueue.main.async { self?.model.refresh() }
        }
    }

    /// Dropped without its work, undoing out of the edit.
    func drop() {
        info = nil
        styleOpen = false
    }

    func openStyle() {
        beforeStyle = info
        styleOpen = true
    }

    func closeStyle() {
        styleOpen = false
    }

    /// The style sheet's Cancel: its changes go back (the text, where it is and its width stay), and
    /// the keyboard returns.
    func cancelStyle() {
        if let before = beforeStyle {
            change { now in
                let kept = (now.text, now.x, now.y, now.width)
                now = before
                (now.text, now.x, now.y, now.width) = kept
            }
        }
        styleOpen = false
    }

    /// Copies the selected text (all of it if none is), and with `cut` takes it out.
    func copy(cut: Bool) {
        let text = field as NSString
        let range = selection.length == 0 ? NSRange(location: 0, length: text.length) : selection
        guard range.length > 0 else { return }
        UIPasteboard.general.string = text.substring(with: range)
        if cut {
            fieldChanged(text.replacingCharacters(in: range, with: ""), selection: NSRange(location: range.location, length: 0))
        }
    }

    /// Puts the copied text in place of the selection.
    func paste() {
        guard let add = UIPasteboard.general.string else { return }
        let text = (field as NSString).replacingCharacters(in: selection, with: add)
        fieldChanged(text, selection: NSRange(location: selection.location + (add as NSString).length, length: 0))
    }

    /// Keeps a font file and offers it; the text being edited takes it.
    func importFont(_ url: URL) {
        let bytes: Data
        do {
            bytes = try url.readPickedOrWhy()
        } catch {
            url.dropPickedCopy()
            ImportProblem.tell(tr("{0}: this file couldn't be read.", url.lastPathComponent), reason: ImportProblem.reason(error))
            return
        }
        url.dropPickedCopy()
        guard let typeface = importTextFont(bytes: bytes, fileName: url.lastPathComponent) else {
            ImportProblem.tell(tr("{0}: this isn't a font that can be used.", url.lastPathComponent))
            return
        }
        families = textTypefaces()
        restyle(.font(family: typeface.family))
        model.showDone(tr("Font imported"))
    }

    /// Letters chosen by `taps` quick taps in a row at window point `p` on the text: one puts the
    /// caret at the place nearest it, two choose the word there, three all of it; the field's too, so
    /// what is typed goes there.
    func tap(at p: CGPoint, taps: Int) {
        let pixels = model.pixels
        guard let at = model.windowToCanvas(CGPoint(x: p.x * pixels, y: p.y * pixels)),
              let chosen = model.session.textTap(x: Float(at.x), y: Float(at.y), taps: UInt32(max(taps, 1))) else { return }
        choose(chosen)
    }

    /// The letters the core has `chosen` (first and last), the field's too.
    private func choose(_ chosen: [UInt32]) {
        guard chosen.count == 2 else { return }
        let start = Int(textIndexToUtf16(text: field, index: chosen[0]))
        let end = Int(textIndexToUtf16(text: field, index: chosen[1]))
        selection = NSRange(location: min(start, end), length: abs(end - start))
        refreshLook()
    }

    /// A point of the text's own space (its box, its caret) on the window, in its points: where the
    /// text's map has it on the canvas, through the view.
    func toWindow(_ p: CGPoint) -> CGPoint {
        let m = matrix
        return model.canvasToWindow(CGPoint(x: m[0] * p.x + m[2] * p.y + m[4], y: m[1] * p.x + m[3] * p.y + m[5]))
    }

    /// The text's map, to draw in its own space.
    var transform: CGAffineTransform {
        CGAffineTransform(a: matrix[0], b: matrix[1], c: matrix[2], d: matrix[3], tx: matrix[4], ty: matrix[5])
    }

    /// A move `by` across the canvas, as far across the text's own space (its origin's move).
    private func inText(_ by: CGSize) -> CGSize {
        let m = matrix
        let det = m[0] * m[3] - m[1] * m[2]
        guard abs(det) > 1e-12 else { return by }
        return CGSize(width: (m[3] * by.width - m[2] * by.height) / det, height: (m[0] * by.height - m[1] * by.width) / det)
    }

    /// The text's box on the window in UIKit's own points, the smallest upright rectangle around it:
    /// what the Pencil writes into.
    func boxOnWindow() -> CGRect? {
        guard let info else { return nil }
        let b = bounds(info)
        let corners = [
            CGPoint(x: b.minX, y: b.minY), CGPoint(x: b.maxX, y: b.minY),
            CGPoint(x: b.maxX, y: b.maxY), CGPoint(x: b.minX, y: b.maxY),
        ].map { toWindow($0) }
        let xs = corners.map(\.x)
        let ys = corners.map(\.y)
        guard let left = xs.min(), let right = xs.max(), let top = ys.min(), let bottom = ys.max() else { return nil }
        return Interface.shared.onWindow(CGRect(x: left, y: top, width: right - left, height: bottom - top))
    }

    /// Moves the text by a drag between two window points.
    func move(from: CGPoint, to: CGPoint) {
        let pixels = model.pixels
        guard let a = model.windowToCanvas(CGPoint(x: from.x * pixels, y: from.y * pixels)),
              let b = model.windowToCanvas(CGPoint(x: to.x * pixels, y: to.y * pixels)) else { return }
        // (in the text's own space, turned and scaled as it is)
        let by = inText(CGSize(width: b.x - a.x, height: b.y - a.y))
        change {
            $0.x += Float(by.width)
            $0.y += Float(by.height)
        }
    }

    /// What a finger at window point `p` takes, as the core decides: a handle of the letters chosen
    /// or the caret, a side's dot, the text, or nothing of it. As near on the screen whatever the
    /// zoom, and no nearer in a smaller interface.
    func press(at p: CGPoint) -> TextPress {
        let pixels = model.pixels
        let point = max(pixels, pixels / Interface.shared.scale)
        return model.session.textPressAt(
            x: Float(p.x * pixels), y: Float(p.y * pixels),
            reach: Float(handleReach * point), sideReach: Float(sideReach * point), dot: 0
        )
    }

    /// A drag of what `press` took begins at window point `p`; false when it took no handle or side.
    func beginDrag(_ press: TextPress, from p: CGPoint) -> Bool {
        let pixels = model.pixels
        let x = Float(p.x * pixels)
        let y = Float(p.y * pixels)
        switch press {
        case let .handle(handle):
            return model.session.textHandleBegin(handle: handle, x: x, y: y)
        case let .side(side):
            return model.session.textSideBegin(side: side, x: x, y: y)
        case .text, .outside:
            return false
        }
    }

    /// What is dragged follows the drag: the letters chosen change, or the text wraps to the box's
    /// new width.
    func drag(_ press: TextPress, to p: CGPoint) {
        let pixels = model.pixels
        let x = Float(p.x * pixels)
        let y = Float(p.y * pixels)
        switch press {
        case .handle:
            if let chosen = model.session.textHandleDrag(x: x, y: y) {
                choose(chosen)
            }
        case .side:
            if let next = model.session.textSideDrag(x: x, y: y) {
                info = next
                render()
            }
        case .text, .outside:
            break
        }
    }

    func endDrag(_ press: TextPress) {
        if case .side = press {
            model.session.textSideEnd()
            model.refresh()
        }
    }

    /// Brings the text up over `bottom` (window points), where the keyboard or the style sheet covers
    /// it.
    func keepInSight(bottom: CGFloat) {
        guard info != nil else { return }
        let pixels = model.pixels
        if model.session.textKeepInSight(top: Float(Pc.barShown * pixels), bottom: Float(bottom * pixels)) {
            model.refreshView()
        }
    }

    /// Inside editing text, a change to its box's width undone or redone, the text still edited;
    /// false if there is none.
    func stepBox(undo: Bool) -> Bool {
        let session = model.session
        guard let name = undo ? session.textBoxUndo() : session.textBoxRedo() else { return false }
        if let id = session.editingText(), let text = session.layerText(id: id) {
            info = text
        }
        render()
        let shown = localizedHistoryStepName(source: name)
        model.showNotice(undo ? tr("Undo {0}", shown) : tr("Redo {0}", shown), kind: .step)
        model.refresh()
        return true
    }

    /// The canvas's dots per inch.
    var dpi: Float {
        max(model.session.info().dpi, 1)
    }

    /// The text's box on the canvas, pixels.
    func bounds(_ t: TextInfo) -> CGRect {
        TextFonts.wait()
        let b = textBox(info: t)
        guard b.count == 4 else { return .zero }
        return CGRect(x: CGFloat(b[0]), y: CGFloat(b[1]), width: CGFloat(b[2]), height: CGFloat(b[3]))
    }

    /// Where the caret before `index` (a UTF-16 place) stands on the canvas: x, its top and bottom;
    /// nil for vertical text.
    func caret(_ t: TextInfo, _ index: Int) -> [Float]? {
        TextFonts.wait()
        let at = textIndexFromUtf16(text: t.text, utf16: UInt32(max(index, 0)))
        let found = textCaret(info: t, index: at)
        return found.count == 3 ? found : nil
    }

    /// The letters from `start` to `end` (UTF-16 places) ringed in blue, as a picture of the canvas.
    func chosen(_ t: TextInfo, _ start: Int, _ end: Int) -> TextPicture? {
        TextFonts.wait()
        let from = textIndexFromUtf16(text: t.text, utf16: UInt32(max(start, 0)))
        let to = textIndexFromUtf16(text: t.text, utf16: UInt32(max(end, 0)))
        return drawChosenText(info: t, start: from, end: to, ring: boxLineArgb)
    }
}

/// The field the keyboard types into, out of sight; the bar above the keyboard rides on it.
private struct TextInputHost: UIViewRepresentable {
    let tool: TextTool
    let onUndo: () -> Void
    let onRedo: () -> Void

    /// Undo and redo are the app's, not the field's (a width change goes back a step at a time).
    /// Handwriting with the Pencil over the text's box comes here too: the interaction for it is on
    /// the window, where the box is drawn.
    final class Field: UITextView {
        var onUndo: () -> Void = {}
        var onRedo: () -> Void = {}
        var scribble: UIInteraction?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard let scribble else { return }
            scribble.view?.removeInteraction(scribble)
            window?.addInteraction(scribble)
        }

        override var keyCommands: [UIKeyCommand]? {
            let commands = [
                UIKeyCommand(input: "z", modifierFlags: .command, action: #selector(Field.undoAsked)),
                UIKeyCommand(input: "z", modifierFlags: [.command, .shift], action: #selector(Field.redoAsked)),
            ]
            commands.forEach { $0.wantsPriorityOverSystemBehavior = true }
            return commands
        }

        @objc func undoAsked() {
            onUndo()
        }

        @objc func redoAsked() {
            onRedo()
        }
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        let tool: TextTool
        /// The field is being told what the tool holds: what it says back is its own doing.
        var updating = false
        weak var field: UIView?
        /// What the Pencil's handwriting asks of the text (its interaction keeps it weakly).
        let scribble: TextScribble

        init(tool: TextTool) {
            self.tool = tool
            scribble = TextScribble(tool: tool)
        }

        func textViewDidChange(_ view: UITextView) {
            tool.fieldChanged(view.text, selection: view.selectedRange)
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            if !updating {
                tool.selectionChanged(view.selectedRange)
            }
        }

        @objc func editStyle() {
            tool.openStyle()
        }

        /// The keyboard comes, goes or changes: how much of the window it covers. One docked is as
        /// wide as the screen and stands on its foot; floating or split it covers nothing for good.
        @objc func keyboardMoved(_ note: Notification) {
            guard let window = field?.window,
                  let frame = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue else { return }
            let screen = window.screen.bounds
            let docked = frame.width >= screen.width - 1 && frame.maxY >= screen.maxY - 1
            let here = window.convert(frame, from: window.screen.coordinateSpace)
            let covered = docked ? max(window.bounds.maxY - here.minY, 0) : 0
            if tool.covered != covered {
                tool.covered = covered
            }
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(tool: tool)
    }

    private func bar(_ coordinator: Coordinator) -> UIView {
        let bar = UIView(frame: CGRect(x: 0, y: 0, width: 100, height: 44))
        bar.backgroundColor = UIColor(Look.shared.light ? Color(argb: 0xFFE9_ECED) : Color(argb: 0xFF2B_2B2B))
        let button = UIButton(type: .system)
        button.setTitle(tr("Edit style"), for: .normal)
        button.setTitleColor(UIColor(sheetInk), for: .normal)
        button.titleLabel?.font = .systemFont(ofSize: 15)
        button.addTarget(coordinator, action: #selector(Coordinator.editStyle), for: .touchUpInside)
        button.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(button)
        NSLayoutConstraint.activate([
            button.trailingAnchor.constraint(equalTo: bar.trailingAnchor, constant: -24),
            button.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
        ])
        return bar
    }

    func makeUIView(context: Context) -> UITextView {
        let view = Field(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        view.onUndo = onUndo
        view.onRedo = onRedo
        view.alpha = 0.01
        view.autocorrectionType = .no
        view.delegate = context.coordinator
        view.inputAccessoryView = bar(context.coordinator)
        context.coordinator.scribble.field = view
        context.coordinator.field = view
        NotificationCenter.default.addObserver(
            context.coordinator, selector: #selector(Coordinator.keyboardMoved(_:)),
            name: UIResponder.keyboardWillChangeFrameNotification, object: nil
        )
        view.scribble = UIIndirectScribbleInteraction(delegate: context.coordinator.scribble)
        return view
    }

    static func dismantleUIView(_ view: UITextView, coordinator _: Coordinator) {
        if let field = view as? Field, let scribble = field.scribble {
            scribble.view?.removeInteraction(scribble)
            field.scribble = nil
        }
    }

    func updateUIView(_ view: UITextView, context: Context) {
        // text set moves the selection to its end: new text stays all selected, for typing over
        let selection = tool.selection
        context.coordinator.updating = true
        if view.text != tool.field {
            view.text = tool.field
        }
        if view.selectedRange != selection {
            view.selectedRange = selection
        }
        context.coordinator.updating = false
        let wanted = tool.keyboard && !tool.styleOpen
        DispatchQueue.main.async {
            if wanted, !view.isFirstResponder {
                view.becomeFirstResponder()
            } else if !wanted, view.isFirstResponder {
                view.resignFirstResponder()
            }
        }
    }
}

/// Text being edited: its box drawn over the canvas, a hidden field the keyboard types into, and a
/// bar above the keyboard with the style sheet's button. Tapping outside the box keeps the text.
struct TextEditing: View {
    let model: CanvasModel
    let screen: CGSize

    @State private var sheetExpanded = false

    private func boxCorners(_ tool: TextTool, _ info: TextInfo) -> [CGPoint] {
        let b = tool.bounds(info)
        return [
            CGPoint(x: b.minX, y: b.minY), CGPoint(x: b.maxX, y: b.minY),
            CGPoint(x: b.maxX, y: b.maxY), CGPoint(x: b.minX, y: b.maxY),
        ].map { tool.toWindow($0) }
    }

    /// Text the keyboard or the style sheet covers is brought up over it.
    private func keepInSight(_ tool: TextTool) {
        let under = max(tool.covered / Interface.shared.scale, tool.styleOpen ? sheetTall(screen, expanded: sheetExpanded) : 0)
        if under > 0 {
            tool.keepInSight(bottom: screen.height - under)
        }
    }

    var body: some View {
        let tool = model.text
        if let info = tool.info {
            ZStack(alignment: .bottom) {
                TextTouchSurface(model: model)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                TextBox(model: model, tool: tool, info: info, corners: boxCorners(tool, info))
                TextInputHost(tool: tool, onUndo: { model.undo() }, onRedo: { model.redo() })
                    .frame(width: 1, height: 1)
                    .opacity(0.01)
                    .allowsHitTesting(false)
                if tool.styleOpen {
                    TextStyleSheet(tool: tool, info: info, screen: screen, expanded: $sheetExpanded)
                }
            }
            // (also as lines are typed)
            .onChange(of: tool.covered, initial: true) { _, _ in keepInSight(tool) }
            .onChange(of: tool.styleOpen) { _, open in
                if !open { sheetExpanded = false }
                keepInSight(tool)
            }
            .onChange(of: sheetExpanded) { _, _ in keepInSight(tool) }
            .onChange(of: screen) { _, _ in keepInSight(tool) }
            .onChange(of: info.text) { _, _ in keepInSight(tool) }
        }
    }
}

/// The ownership transition is irreversible within one contact sequence.
enum TextContactOwner: Equatable {
    case tentative, background, navigation, manipulation, frozen

    func next(secondFinger: Bool, pastSlop: Bool) -> Self {
        switch self {
        case .tentative:
            if secondFinger { return .navigation }
            return pastSlop ? .manipulation : self
        case .manipulation:
            return secondFinger ? .frozen : self
        case .background, .navigation, .frozen:
            return self
        }
    }
}

/// Pure centroid and span step, also used by the native touch surface's regression tests.
struct TextViewportStep {
    let pivot: CGPoint
    let pan: CGPoint
    let zoom: CGFloat

    static func between(_ previous: [CGPoint], _ current: [CGPoint]) -> Self? {
        guard previous.count == current.count, (1 ... 2).contains(previous.count),
              (previous + current).allSatisfy({ $0.x.isFinite && $0.y.isFinite }) else { return nil }
        let oldSum = previous.reduce(CGPoint.zero) { CGPoint(x: $0.x + $1.x, y: $0.y + $1.y) }
        let newSum = current.reduce(CGPoint.zero) { CGPoint(x: $0.x + $1.x, y: $0.y + $1.y) }
        let count = CGFloat(previous.count)
        let pivot = CGPoint(x: oldSum.x / count, y: oldSum.y / count)
        let pan = CGPoint(x: (newSum.x - oldSum.x) / count, y: (newSum.y - oldSum.y) / count)
        var zoom: CGFloat = 1
        if previous.count == 2 {
            let span = hypot(previous[1].x - previous[0].x, previous[1].y - previous[0].y)
            if span > 0.001 {
                zoom = hypot(current[1].x - current[0].x, current[1].y - current[0].y) / span
            }
        }
        guard [pivot.x, pivot.y, pan.x, pan.y, zoom].allSatisfy({ $0.isFinite }), zoom > 0 else { return nil }
        return Self(pivot: pivot, pan: pan, zoom: zoom)
    }
}

/// A local hit surface, not a window-wide recognizer. Only touches beginning on the
/// text canvas enter here; the inspector, keyboard and other chrome keep their own input.
private struct TextTouchSurface: UIViewRepresentable {
    let model: CanvasModel

    final class Surface: UIView {
        weak var model: CanvasModel?
        private var owner = TextContactOwner.tentative
        private var editID: UInt64?
        private var tapEditID: UInt64?
        private var press = TextPress.outside
        private var primary: ObjectIdentifier?
        private var origins: [ObjectIdentifier: CGPoint] = [:]
        private var points: [ObjectIdentifier: CGPoint] = [:]
        private var peak = 0
        private var moved = false
        private var dragging = false
        private var beganAt: TimeInterval = 0
        private var start = CGPoint.zero
        private var last = CGPoint.zero
        private var taps = 0
        private var lastUp: TimeInterval = -Double.infinity
        private var lastAt = CGPoint.zero

        private var liveModel: CanvasModel? {
            guard let model, let editID, model.session.editingText() == editID, model.text.info != nil else { return nil }
            return model
        }

        private func finishManipulation() {
            if dragging, let model = liveModel {
                model.text.endDrag(press)
            }
            dragging = false
        }

        func cancelEditTouch() {
            finishManipulation()
            origins.removeAll()
            points.removeAll()
            editID = nil
            primary = nil
            owner = .frozen
            taps = 0
        }

        override func touchesBegan(_ touches: Set<UITouch>, with _: UIEvent?) {
            guard let model, model.text.info != nil else { cancelEditTouch(); return }
            if points.isEmpty {
                guard let first = touches.min(by: { $0.timestamp < $1.timestamp }) else { return }
                editID = model.session.editingText()
                guard editID != nil else { return }
                if tapEditID != editID {
                    taps = 0
                    tapEditID = editID
                }
                primary = ObjectIdentifier(first)
                start = first.location(in: self)
                last = start
                beganAt = first.timestamp
                moved = false
                dragging = false
                peak = 0
                press = model.text.press(at: start)
                owner = press == .outside ? .background : .tentative
                if owner == .background { taps = 0 }
            } else if liveModel == nil {
                cancelEditTouch()
                return
            }
            for touch in touches {
                let id = ObjectIdentifier(touch)
                let at = touch.location(in: self)
                origins[id] = at
                points[id] = at
            }
            peak = max(peak, points.count)
            if points.count > 1 {
                taps = 0
                // History taps require background contacts; a finger on text turns this into navigation.
                if owner == .background, points.values.contains(where: { model.text.press(at: $0) != .outside }) {
                    owner = .navigation
                }
                let next = owner.next(secondFinger: true, pastSlop: false)
                if next == .frozen { finishManipulation() }
                owner = next
            }
        }

        /// Only a stable set of one or two contacts moves the view. Adding or lifting
        /// a finger never changes the pivot or span in the same gesture step.
        private func navigationStep(before: [ObjectIdentifier: CGPoint], model: CanvasModel) {
            guard moved, points.count == before.count, (1 ... 2).contains(points.count),
                  Set(points.keys) == Set(before.keys) else { return }
            guard let step = TextViewportStep.between(Array(before.values), Array(points.values)) else { return }
            let pixels = model.pixels
            let values = [step.pivot.x * pixels, step.pivot.y * pixels, step.pan.x * pixels, step.pan.y * pixels, step.zoom]
            guard values.allSatisfy({ Float($0).isFinite }),
                  step.pan != .zero || step.zoom != 1 else { return }
            model.session.viewGesture(
                pivotX: Float(step.pivot.x * pixels), pivotY: Float(step.pivot.y * pixels),
                panX: Float(step.pan.x * pixels), panY: Float(step.pan.y * pixels),
                scale: Float(step.zoom), rotation: 0
            )
            model.refreshView()
        }

        private func advance(_ touches: Set<UITouch>) {
            guard let model = liveModel else { cancelEditTouch(); return }
            let before = points
            for touch in touches {
                let id = ObjectIdentifier(touch)
                guard let origin = origins[id], points[id] != nil else { continue }
                let at = touch.location(in: self)
                points[id] = at
                moved = moved || hypot(at.x - origin.x, at.y - origin.y) > editTapSlop
            }
            let tool = model.text
            if owner == .tentative, let primary, let at = points[primary] {
                let threshold: CGFloat
                switch press {
                case .handle, .side: threshold = 8
                case .text, .outside: threshold = editTapSlop
                }
                if hypot(at.x - start.x, at.y - start.y) > threshold {
                    owner = owner.next(secondFinger: false, pastSlop: true)
                    taps = 0
                    switch press {
                    case .handle, .side:
                        dragging = tool.beginDrag(press, from: start)
                    case .text:
                        tool.keyboard = true
                        dragging = true
                    case .outside:
                        break
                    }
                }
            }
            switch owner {
            case .background, .navigation:
                navigationStep(before: before, model: model)
            case .manipulation:
                if dragging, let primary, let at = points[primary] {
                    switch press {
                    case .handle, .side: tool.drag(press, to: at)
                    case .text:
                        if at != last { tool.move(from: last, to: at) }
                    case .outside: break
                    }
                    last = at
                }
            case .tentative, .frozen:
                break
            }
        }

        override func touchesMoved(_ touches: Set<UITouch>, with _: UIEvent?) {
            advance(touches)
        }

        override func touchesEnded(_ touches: Set<UITouch>, with _: UIEvent?) {
            guard liveModel != nil else { cancelEditTouch(); return }
            advance(touches)
            for touch in touches {
                let id = ObjectIdentifier(touch)
                origins[id] = nil
                points[id] = nil
            }
            guard points.isEmpty, let model = liveModel else { return }
            let now = touches.map(\.timestamp).max() ?? beganAt
            let tool = model.text
            switch owner {
            case .tentative:
                if !moved, now - beganAt <= longestTap {
                    tool.keyboard = true
                    let again = (1 ... 2).contains(taps) && beganAt - lastUp <= tapsApart
                        && hypot(start.x - lastAt.x, start.y - lastAt.y) <= tapsReach
                    taps = again ? taps + 1 : 1
                    lastUp = now
                    lastAt = start
                    tool.tap(at: start, taps: taps)
                }
            case .background:
                if !moved, now - beganAt <= editTapSeconds {
                    switch peak {
                    case 1: tool.end(keep: true)
                    case 2: model.undoByPerson()
                    case 3 ... Int.max: model.redoByPerson()
                    default: break
                    }
                }
            case .manipulation:
                finishManipulation()
            case .navigation, .frozen:
                break
            }
            editID = nil
            primary = nil
        }

        override func touchesCancelled(_: Set<UITouch>, with _: UIEvent?) {
            cancelEditTouch()
        }
    }

    func makeUIView(context _: Context) -> Surface {
        let view = Surface()
        view.backgroundColor = .clear
        view.isMultipleTouchEnabled = true
        view.model = model
        return view
    }

    func updateUIView(_ view: Surface, context _: Context) {
        if view.model !== model {
            view.cancelEditTouch()
            view.model = model
        }
    }

    static func dismantleUIView(_ view: Surface, coordinator _: ()) {
        view.cancelEditTouch()
        view.model = nil
    }
}

/// The text's box: a thin blue line around where it is drawn, a dot at the middle of each side
/// (dragged, its width), the caret, or the chosen letters ringed with a handle at each end.
private struct TextBox: View {
    let model: CanvasModel
    let tool: TextTool
    let info: TextInfo
    let corners: [CGPoint]

    var body: some View {
        let length = (info.text as NSString).length
        let start = min(max(tool.selection.location, 0), length)
        let end = min(start + tool.selection.length, length)
        let caretStart = tool.caret(info, start)
        let caretEnd = tool.caret(info, end)
        let picture = info.vertical || start == end ? nil : tool.chosen(info, start, end)
        let ringed = picture.flatMap { p in
            CanvasModel.image(ThumbnailImage(width: p.width, height: p.height, rgba: p.rgba)).map { (Image(uiImage: $0), p) }
        }
        let view = model.viewMatrix.map { CGFloat($0) }
        let pixels = model.pixels
        Canvas { context, _ in
            var path = Path()
            path.addLines(corners)
            path.closeSubpath()
            context.stroke(path, with: .color(boxOutline), lineWidth: 1)
            let middles = [
                CGPoint(x: (corners[0].x + corners[3].x) / 2, y: (corners[0].y + corners[3].y) / 2),
                CGPoint(x: (corners[1].x + corners[2].x) / 2, y: (corners[1].y + corners[2].y) / 2),
            ]
            for at in middles {
                let r = sideDot / 2
                context.fill(Path(ellipseIn: CGRect(x: at.x - r, y: at.y - r, width: r * 2, height: r * 2)), with: .color(boxOutline))
            }
            // vertical text spreads its letters apart, so it shows none of this
            guard !info.vertical else { return }
            func spot(_ caret: [Float]?, bottom: Bool) -> CGPoint? {
                caret.map { tool.toWindow(CGPoint(x: CGFloat($0[0]), y: CGFloat(bottom ? $0[2] : $0[1]))) }
            }
            func bar(_ a: CGPoint, _ b: CGPoint) {
                var line = Path()
                line.move(to: a)
                line.addLine(to: b)
                context.stroke(line, with: .color(boxLine), lineWidth: 2)
            }
            if start == end {
                if let top = spot(caretStart, bottom: false), let bottom = spot(caretStart, bottom: true) {
                    bar(top, bottom)
                }
                return
            }
            if let (image, p) = ringed, view.count == 6 {
                var canvas = context
                canvas.scaleBy(x: 1 / pixels, y: 1 / pixels)
                canvas.concatenate(CGAffineTransform(a: view[0], b: view[1], c: view[2], d: view[3], tx: view[4], ty: view[5]))
                // in the text's own space, turned and scaled as it is
                canvas.concatenate(tool.transform)
                canvas.draw(image, in: CGRect(x: CGFloat(p.x), y: CGFloat(p.y), width: CGFloat(p.width), height: CGFloat(p.height)))
            }
            guard let top = spot(caretStart, bottom: false), let bottom = spot(caretEnd, bottom: true),
                  let startFoot = spot(caretStart, bottom: true), let endTop = spot(caretEnd, bottom: false) else { return }
            bar(top, startFoot)
            bar(endTop, bottom)
            for at in [top, bottom] {
                context.fill(Path(ellipseIn: CGRect(x: at.x - 6, y: at.y - 6, width: 12, height: 12)), with: .color(boxLine))
            }
        }
        .allowsHitTesting(false)
    }
}

/// Character style affects the selected range, or subsequent typing at a caret.
enum TextStyleScope: Equatable {
    case whole, selection, typing
}

func textStyleScope(length: Int, first: Int, last: Int) -> TextStyleScope {
    let count = max(0, length)
    let start = min(count, max(0, min(first, last)))
    let end = min(count, max(0, max(first, last)))
    if count == 0 || (start == 0 && end == count) { return .whole }
    return start == end ? .typing : .selection
}

/// The style sheet in the keyboard's place: a bar (the keyboard back, cut, copy and paste, import a
/// font, Cancel, Done); then Typeface, Design and Attributes. Compact by default, with an
/// expansion control that leaves the current text edit intact.
private struct TextStyleSheet: View {
    let tool: TextTool
    let info: TextInfo
    let screen: CGSize
    @Binding var expanded: Bool

    @State private var page = 0
    @State private var fontAsked = false

    private func sheetIcon(_ icon: PcIcon, size: CGFloat, tap: @escaping () -> Void) -> some View {
        PcIconView(icon, size: size, color: capsuleInk)
            .frame(width: 41, height: 40)
            .contentShape(Rectangle())
            .onTapGesture(perform: tap)
    }

    private var bar: some View {
        HStack(spacing: 4) {
            PcIconView(PcIcons.keyboard, size: 40, color: capsuleInk)
                .frame(width: 44, height: 44)
                .background(Circle().fill(keyboardDisc))
                .contentShape(Circle())
                .onTapGesture {
                    tool.closeStyle()
                    tool.keyboard = true
                }
                .accessibilityLabel(Text(verbatim: tr("Keyboard")))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    HStack(spacing: 7) {
                        sheetIcon(PcIcons.textCut, size: 40) { tool.copy(cut: true) }
                        sheetIcon(PcIcons.textCopy, size: 40) { tool.copy(cut: false) }
                        sheetIcon(PcIcons.textPaste, size: 40) { tool.paste() }
                    }
                    .background(RoundedRectangle(cornerRadius: 12, style: .circular).fill(sheetCapsule))
                    HStack(spacing: 0) {
                        word(tr("Import")) { fontAsked = true }
                    }
                    .frame(height: 43)
                    .background(Capsule().fill(sheetCapsule))
                }
                .padding(.horizontal, 2)
            }
            PcIconView(PcIcons.cross, size: 24, color: capsuleInk)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
                .onTapGesture { tool.cancelStyle() }
                .accessibilityLabel(Text(verbatim: tr("Cancel")))
            PcIconView(PcIcons.chevronDown, size: 24, color: capsuleInk)
                .rotationEffect(.degrees(expanded ? 0 : 180))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
                .onTapGesture { expanded.toggle() }
                .accessibilityLabel(Text(verbatim: expanded ? tr("Collapse") : tr("Expand")))
            PcIconView(PcIcons.doneTick, size: 40, color: .white)
                .frame(width: 44, height: 45)
                .background(Capsule().fill(doneBlue))
                .contentShape(Capsule())
                .onTapGesture { tool.end(keep: true) }
                .accessibilityLabel(Text(verbatim: tr("Done")))
        }
        .padding(.horizontal, 8)
        .frame(height: 52)
        .background(sheetBar)
    }

    private func word(_ label: String, tap: @escaping () -> Void) -> some View {
        Text(verbatim: label)
            .font(.system(size: 15))
            .foregroundStyle(capsuleInk)
            .padding(.horizontal, 14)
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .onTapGesture(perform: tap)
    }

    private var scopeBar: some View {
        let count = (tool.field as NSString).length
        let start = min(max(0, tool.selection.location), count)
        let end = start + min(max(0, tool.selection.length), count - start)
        let scope = textStyleScope(length: count, first: start, last: end)
        let label: String
        switch scope {
        case .whole: label = tr("Whole text")
        case .selection: label = tr("Selected characters")
        case .typing: label = tr("Next typed characters")
        }
        return HStack(spacing: 6) {
            Text(verbatim: label)
                .font(.system(size: 12))
                .foregroundStyle(sheetInk)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button {
                tool.selectionChanged(NSRange(location: 0, length: count))
            } label: {
                Text(verbatim: tr("Select All"))
                    .font(.system(size: 12))
                    .foregroundStyle(sheetInk.opacity(scope == .whole ? 0.55 : 1))
                    .padding(.horizontal, 9)
                    .padding(.vertical, 6)
                    .background(RoundedRectangle(cornerRadius: 8).fill(sheetCapsule))
            }
            .buttonStyle(.plain)
            .disabled(scope == .whole)
        }
        .padding(.horizontal, 8)
        .frame(height: 34)
    }

    /// Three flexible tabs when the four cards cannot fit side by side.
    private var switcher: some View {
        HStack(spacing: 2) {
            let labels = [tr("Typeface"), tr("Design"), tr("Attributes")]
            ForEach(labels.indices, id: \.self) { i in
                Text(verbatim: labels[i])
                    .font(.system(size: 13))
                    .foregroundStyle(i == page ? Color.white : capsuleInk)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity)
                    .frame(height: 30)
                    .background(Capsule().fill(i == page ? Pc.accent : Color.clear))
                    .contentShape(Capsule())
                    .onTapGesture { page = i }
            }
        }
        .padding(2)
        .frame(height: 34)
        .background(Capsule().fill(segmentTrack))
        .padding(.horizontal, 8)
        .frame(maxWidth: .infinity)
        .frame(height: 45)
    }

    private func rows(_ count: Int, _ cell: @escaping (Int) -> Cell) -> some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(spacing: 0) {
                ForEach(0 ..< count, id: \.self) { cell($0) }
            }
            .padding(.top, 6)
        }
        .padding(.leading, 10)
        .padding(.trailing, 17)
    }

    private var fontCard: some View {
        let look = tool.shownLook(info)
        return SheetCard(title: tr("Font"), shape: UnevenRoundedRectangle(topLeadingRadius: cardCorner, bottomLeadingRadius: cardCorner, style: .circular)) {
            rows(tool.families.count) { i in
                let f = tool.families[i]
                return Cell(name: f.name, selected: f.family == look.font, font: .custom(f.name, size: 15)) {
                    tool.restyle(.font(family: f.family))
                }
            }
        }
    }

    private var styleCard: some View {
        let look = tool.shownLook(info)
        return SheetCard(title: tr("Style"), shape: UnevenRoundedRectangle(bottomTrailingRadius: cardCorner, topTrailingRadius: cardCorner, style: .circular)) {
            rows(tool.styles.count) { i in
                let s = tool.styles[i]
                return Cell(name: s, selected: s == look.style, font: .system(size: 15)) {
                    tool.restyle(.style(name: s))
                }
            }
        }
    }

    private func pt(_ px: Float) -> Float {
        px * 72 / tool.dpi
    }

    private var designCard: some View {
        // the letters chosen's, but the leading the whole text's
        let look = tool.shownLook(info)
        return SheetCard(title: tr("Design"), shape: RoundedRectangle(cornerRadius: cardCorner, style: .circular)) {
            ScrollView(.vertical, showsIndicators: true) {
                VStack(spacing: 0) {
                    DesignRow(label: tr("Size"), value: sizeToSlider(look.size), shown: String(format: "%.1fpt", pt(look.size)), fromMiddle: false) { v in
                        tool.restyle(.size(size: sliderToSize(v)))
                    }
                    DesignRow(label: tr("Kerning"), value: look.kerning / 2 + 0.5, shown: String(format: "%.1f%%", look.kerning * 100)) { v in
                        tool.restyle(.kerning(value: v * 2 - 1))
                    }
                    DesignRow(label: tr("Tracking"), value: look.tracking / 2 + 0.5, shown: String(format: "%.1f%%", look.tracking * 100)) { v in
                        tool.restyle(.tracking(value: v * 2 - 1))
                    }
                    DesignRow(label: tr("Leading"), value: info.leading / 2 + 0.5, shown: "\(wholeNumber(pt(info.leading * info.size)))pt") { v in
                        tool.change { $0.leading = v * 2 - 1 }
                    }
                    DesignRow(label: tr("Baseline"), value: look.baseline / 2 + 0.5, shown: "\(wholeNumber(pt(look.baseline * look.size)))pt") { v in
                        tool.restyle(.baseline(value: v * 2 - 1))
                    }
                    DesignRow(label: tr("Opacity"), value: look.opacity, shown: String(format: "%.1f%%", look.opacity * 100), fromMiddle: false) { v in
                        tool.restyle(.opacity(value: v))
                    }
                }
                .padding(.horizontal, 4)
            }
        }
    }

    private func attribute(_ icon: PcIcon, on: Bool, size: CGFloat, tall: CGFloat, tap: @escaping () -> Void) -> some View {
        PcIconView(icon, size: size, color: on ? .white : sheetInk)
            .frame(maxWidth: .infinity)
            .frame(height: tall)
            .background(RoundedRectangle(cornerRadius: 8, style: .circular).fill(on ? Pc.accent : buttonFill))
            .contentShape(Rectangle())
            .onTapGesture(perform: tap)
    }

    private func attributesCard(wide: Bool) -> some View {
        let aligns: [(TextAlignment, PcIcon)] = [
            (.left, PcIcons.alignLeft), (.center, PcIcons.alignCenter), (.right, PcIcons.alignRight), (.justify, PcIcons.alignJustify),
        ]
        let gridTall: CGFloat = wide ? 36 : 35
        let perRow = wide ? 4 : 2
        // underline and outline the letters chosen's (on for all of them unless all have it already)
        let look = tool.shownLook(info)
        return SheetCard(title: tr("Attributes"), shape: RoundedRectangle(cornerRadius: cardCorner, style: .circular)) {
            ScrollView(.vertical, showsIndicators: true) {
                VStack(spacing: wide ? 20 : 4) {
                    ForEach(Array(stride(from: 0, to: aligns.count, by: perRow)), id: \.self) { first in
                        HStack(spacing: 4) {
                            ForEach(first ..< first + perRow, id: \.self) { i in
                                attribute(aligns[i].1, on: info.align == aligns[i].0, size: 32, tall: gridTall) {
                                    tool.change { $0.align = aligns[i].0 }
                                }
                            }
                        }
                    }
                    let looks = HStackOrStack(wide: wide) {
                        attribute(PcIcons.textUnderline, on: look.underline, size: 38, tall: 36) { tool.restyle(.underline(on: !look.underline)) }
                        attribute(PcIcons.textOutline, on: look.outline, size: 38, tall: 36) { tool.restyle(.outline(on: !look.outline)) }
                        attribute(PcIcons.textVertical, on: info.vertical, size: 41, tall: 36) { tool.change { $0.vertical.toggle() } }
                    }
                    looks
                    HStack(spacing: 0) {
                        // two serif capitals all but touching
                        Text(verbatim: tr("TT"))
                            .font(.system(size: 26.5, design: .serif))
                            .tracking(-0.5)
                            .foregroundStyle(sheetInk)
                        Spacer(minLength: 0)
                        PcSwitch(on: info.allCaps)
                    }
                    .contentShape(Rectangle())
                    .onTapGesture { tool.change { $0.allCaps.toggle() } }
                    .padding(.top, wide ? 4 : 0)
                }
                .padding(.horizontal, wide ? 10 : 6.5)
                .padding(.top, wide ? 6 : 7)
            }
        }
    }

    var body: some View {
        let wide = screen.width >= wideSheet
        VStack(spacing: 0) {
            bar
            scopeBar
            // Wide: all four cards together. Narrow: three dedicated pages.
            GeometryReader { place in
                let room = place.size.width - 20
                HStack(spacing: 0) {
                    if wide {
                        let total: CGFloat = 263.5 + 184.5 + 328 + 325
                        let left = room - 12
                        fontCard.frame(width: left * 263.5 / total)
                        Spacer().frame(width: 2)
                        styleCard.frame(width: left * 184.5 / total)
                        Spacer().frame(width: 5)
                        designCard.frame(width: left * 328 / total)
                        Spacer().frame(width: 5)
                        attributesCard(wide: true).frame(width: left * 325 / total)
                    } else if page == 0 {
                        fontCard.frame(width: (room - 2) * 424.5 / 722)
                        Spacer().frame(width: 2)
                        styleCard.frame(width: (room - 2) * 297.5 / 722)
                    } else if page == 1 {
                        designCard.frame(width: max(0, room))
                    } else {
                        attributesCard(wide: room >= 320).frame(width: max(0, room))
                    }
                }
                .padding(.horizontal, 10)
            }
            if wide {
                Spacer().frame(height: 8)
            } else {
                switcher
            }
        }
        .frame(height: sheetTall(screen, expanded: expanded))
        .background(sheetFill)
        // a touch on the sheet between its controls stays in it: it doesn't end the editing
        .contentShape(Rectangle())
        .onTapGesture {}
        .filePicker(isPresented: $fontAsked, types: [.font]) { urls in
            if let url = urls.first {
                tool.importFont(url)
            }
        }
    }
}

/// Views in a row, or one under another.
private struct HStackOrStack<Content: View>: View {
    let wide: Bool
    @ViewBuilder let content: () -> Content

    var body: some View {
        if wide {
            HStack(spacing: 4) { content() }
        } else {
            VStack(spacing: 4) { content() }
        }
    }
}

/// A card of the sheet: its title over what it holds.
private struct SheetCard<Outline: Shape, Content: View>: View {
    let title: String
    let shape: Outline
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: title)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(sheetInk)
                .padding(.leading, 20)
                .padding(.top, 16.5)
                .padding(.bottom, 10)
            content()
            Spacer(minLength: 0)
        }
        .frame(maxHeight: .infinity)
        .background(shape.fill(cardFill))
        .clipShape(shape)
    }
}

/// A font or style: its name drawn in that face, the chosen one a blue cell.
private struct Cell: View {
    let name: String
    let selected: Bool
    let font: Font
    let tap: () -> Void

    var body: some View {
        Text(verbatim: name)
            .font(font)
            .foregroundStyle(selected ? Color.white : sheetInk)
            .lineLimit(1)
            .padding(.leading, 10)
            .frame(maxWidth: .infinity, minHeight: 33, maxHeight: 33, alignment: .leading)
            .background(selected ? Pc.accent : Color.clear)
            .contentShape(Rectangle())
            .onTapGesture(perform: tap)
    }
}

/// A design setting: its name, its value in a pill, and a thin bar under them (filled from the left,
/// or a tick in the middle).
private struct DesignRow: View {
    let label: String
    let value: Float
    let shown: String
    var fromMiddle = true
    let onChange: (Float) -> Void

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text(verbatim: label)
                    .font(.system(size: 15))
                    .foregroundStyle(sheetInk)
                Spacer(minLength: 0)
                Text(verbatim: shown)
                    .font(.system(size: 13))
                    .foregroundStyle(sheetInk)
                    .padding(.horizontal, 10)
                    .frame(height: 24)
                    .background(Capsule().fill(buttonFill))
            }
            .padding(.top, 1.5)
            GeometryReader { g in
                let w = g.size.width
                let v = CGFloat(min(max(value, 0), 1))
                let x = min(max(w * v, 8), max(w - 8, 8))
                ZStack(alignment: .leading) {
                    Capsule().fill(designTrack).frame(height: 2)
                    if fromMiddle {
                        Rectangle().fill(designTick).frame(width: 1, height: 10).offset(x: w / 2)
                    } else {
                        Capsule().fill(Pc.accent).frame(width: w * v, height: 2)
                    }
                    Capsule().fill(Color.white).frame(width: 16, height: 10).offset(x: x - 8)
                }
                .frame(width: w, height: 20, alignment: .leading)
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0).onChanged { drag in
                    onChange(Float(min(max(drag.location.x / max(w, 1), 0), 1)))
                })
            }
            .frame(height: 20)
        }
        .padding(.horizontal, 16)
        .frame(height: 58.5)
    }
}

/// Handwriting with the Pencil over the text being edited (Scribble): the box on the canvas is what
/// is written into, and the hidden field takes the letters, as it takes the keyboard's.
final class TextScribble: NSObject, UIIndirectScribbleInteractionDelegate {
    typealias ElementIdentifier = String

    private static let element = "text"
    let tool: TextTool
    weak var field: UITextView?

    init(tool: TextTool) {
        self.tool = tool
    }

    func indirectScribbleInteraction(
        _: UIInteraction, requestElementsIn rect: CGRect, completion: @escaping ([String]) -> Void
    ) {
        // not while the style sheet has the keyboard's place
        guard !tool.styleOpen, let box = tool.boxOnWindow(), box.intersects(rect) else {
            completion([])
            return
        }
        completion([Self.element])
    }

    func indirectScribbleInteraction(_: UIInteraction, isElementFocused _: String) -> Bool {
        field?.isFirstResponder == true
    }

    func indirectScribbleInteraction(_: UIInteraction, frameForElement _: String) -> CGRect {
        tool.boxOnWindow() ?? .zero
    }

    func indirectScribbleInteraction(
        _: UIInteraction, focusElementIfNeeded _: String, referencePoint _: CGPoint,
        completion: @escaping ((UIResponder & UITextInput)?) -> Void
    ) {
        guard let field else {
            completion(nil)
            return
        }
        tool.keyboard = true
        if !field.isFirstResponder {
            field.becomeFirstResponder()
        }
        completion(field)
    }

    func indirectScribbleInteraction(_: UIInteraction, shouldDelayFocusForElement _: String) -> Bool {
        false
    }

    func indirectScribbleInteraction(_: UIInteraction, willBeginWritingInElement _: String) {}

    func indirectScribbleInteraction(_: UIInteraction, didFinishWritingInElement _: String) {}
}
