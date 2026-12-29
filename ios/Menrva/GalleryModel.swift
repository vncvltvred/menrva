import Darwin
import ImageIO
import PDFKit
import SwiftUI
import UIKit

/// A picture brought in as an artwork: its longest side at most this.
private let maxPicture = 4096
/// A PDF's pages are drawn at this resolution, the long side kept within this.
private let pdfDpi: Float = 300
private let pdfMostSide: CGFloat = 4096
/// How long a progress card shows its check, seconds.
private let doneShown = 0.45
/// How often a card's pie is moved on, seconds; of its pie, how much copying a file in takes, how
/// far it creeps while the file is read, and how quickly.
private let cardPoll = 0.05
private let copyShare: Float = 0.6
private let creepTo: Float = 0.95
private let creepStep: Float = 0.03
private let modelExtensions = ["obj", "usdz", "usdc", "usda", "usd"]
private let otherBrushExtensions = ["abr", "gbr", "gih", "vbr", "kpp", "bundle", "sut", "sutg", "myb"]

private let srgbName = "sRGB IEC61966-2.1"
private let p3Name = "Display P3"

extension GalleryArtwork {
    /// Only generated title provenance follows the locale; raw name still owns filenames.
    var displayName: String { generatedUntitled ? tr("Untitled Artwork") : name }

    /// Its width over its height as the gallery shows it: turned as its canvas was left (its
    /// thumbnail is kept so), on its side the other way.
    var shownRatio: CGFloat {
        let upright: CGFloat = width > 0 && height > 0 ? CGFloat(width) / CGFloat(height) : 0.75
        return turns % 2 == 1 ? 1 / upright : upright
    }
}

extension GalleryEntry {
    /// Its folder, which names it in the gallery.
    var dir: String {
        switch self {
        case let .artwork(artwork): artwork.dir
        case let .stack(dir, _, _): dir
        }
    }
}

/// How well a PDF keeps its pictures: JPEG at these qualities, or exactly.
enum PdfQuality {
    static let good: UInt8 = 60
    static let better: UInt8 = 85
    static let best: UInt8 = 100
}

/// A progress card's state: how far it has come (0..1), whether it is done, and the file it is about.
struct ProgressShown: Equatable {
    let progress: Float
    var done = false
    var detail: String?
}

/// Exact native reservation held by one iOS decoder. Failure retires only
/// the original marker-only child; a confirmed publication or live canvas stays.
final class GalleryImportReservation {
    private let store: ArtworkStore
    private let owner: GalleryArtworkReservation
    private var retained = false
    private var finished = false
    private var attemptedReview = false
    private var reviewed: GalleryMobileOpen?

    init?(store: ArtworkStore = Gallery.store, destination: GalleryCreationDestination?) {
        guard let destination, let owner = try? store.reserveNewArtworkForImport(destination: destination) else { return nil }
        self.store = store
        self.owner = owner
    }

    func path() -> String? {
        guard !finished else { return nil }
        return store.reservedNewArtworkPath(reservation: owner)
    }

    func unpackModel(_ source: URL) -> Bool {
        !finished && store.unpackReservedModelArtwork(reservation: owner, source: source.path)
    }

    func unpackLegacy(_ source: URL) -> Bool {
        !finished && store.unpackReservedLegacyArtwork(reservation: owner, source: source.path)
    }

    func reviewPublished() -> GalleryMobileOpen? {
        guard !finished else { return nil }
        if !attemptedReview {
            attemptedReview = true
            reviewed = store.captureReservedImportOpen(reservation: owner)
            if reviewed != nil { retained = true }
        }
        guard let review = reviewed, store.mobileOpenCurrent(review: review) else { return nil }
        return review
    }

    func publication() -> GalleryMobileOpen? {
        // Keep and confirm the first reviewed manifest, including after
        // optional package previews or video material have been brought in.
        reviewPublished()
    }

    func keepLiveCanvas() { if !finished { retained = true } }

    func finish() {
        guard !finished else { return }
        finished = true
        if !retained {
            _ = store.discardNewArtworkReservation(reservation: owner)
        }
        reviewed = nil
    }
}

/// What a file brought in made.
private enum Imported {
    /// The exact saved artwork, never another document at its pathname.
    case made(GalleryMobileOpen)
    /// A picture as a new canvas, or a model to paint on, not yet kept.
    case picture(CanvasSession)
    /// Something that isn't an artwork (brushes, a palette), said in passing.
    case said(String)
    /// The file couldn't be brought in: what the app says of it, and the system's or the core's
    /// reason if there is one (an alert says both, and the log keeps them).
    case failed(String, reason: String? = nil)
}

/// An accepted list is a new owner even when its artwork values are equal.
struct GalleryEarlierCopyListing {
    private(set) var id = UUID()

    mutating func published() { id = UUID() }

    func owns(_ shown: GalleryArtwork, listing: UUID, artworks: [GalleryArtwork]) -> Bool {
        id == listing && artworks.contains {
            $0.dir == shown.dir && $0.name == shown.name && $0.generatedUntitled == shown.generatedUntitled &&
                $0.width == shown.width && $0.height == shown.height && $0.modifiedMs == shown.modifiedMs &&
                $0.turns == shown.turns
        }
    }
}

/// A delete request belongs to one visible listing and one Gallery host.
struct GalleryDeletionTicket: Equatable {
    let id = UUID()
    let listing: UUID
    let host: UUID
}

struct GalleryDeletionOwner {
    private(set) var pending: GalleryDeletionTicket?
    private(set) var presented: GalleryDeletionTicket?

    mutating func begin(listing: UUID, host: UUID) -> GalleryDeletionTicket? {
        guard pending == nil, presented == nil else { return nil }
        let ticket = GalleryDeletionTicket(listing: listing, host: host)
        pending = ticket
        return ticket
    }

    mutating func accept(_ ticket: GalleryDeletionTicket, listing: UUID, reviewed: Bool) -> Bool {
        guard pending == ticket else { return false }
        pending = nil
        guard reviewed, ticket.listing == listing else { return false }
        presented = ticket
        return true
    }

    mutating func cancel(_ ticket: GalleryDeletionTicket) -> Bool {
        guard presented == ticket else { return false }
        presented = nil
        return true
    }

    mutating func consume(_ ticket: GalleryDeletionTicket, listing: UUID) -> Bool {
        cancel(ticket) && ticket.listing == listing
    }

    mutating func retire(host: UUID? = nil) -> Bool {
        guard let current = pending ?? presented, host == nil || current.host == host else { return false }
        pending = nil
        presented = nil
        return true
    }
}

struct GalleryDeletionQuestion {
    let ticket: GalleryDeletionTicket
    let title: String
    let message: String
    let selected: Bool
    let reviews: [GalleryMobilePick]
}

enum GalleryDeletionOutcome: Equatable {
    case changed, incomplete, deleted
}

struct GalleryOpeningQuestion {
    let id = UUID()
    let artwork: GalleryArtwork
    let animated: AnimatedFormat?
    let listing: UUID?
    let visit: UUID
    let review: GalleryMobileOpen
}

struct GalleryEarlierCopyQuestion {
    let id = UUID()
    let listing: UUID
    let artwork: GalleryArtwork
    let review: GalleryMobileEarlierCopy
    let keptMs: UInt64

    init(listing: UUID, artwork: GalleryArtwork, review: GalleryMobileEarlierCopy) {
        self.listing = listing
        self.artwork = artwork
        self.review = review
        self.keptMs = review.offer().keptMs
    }
}

/// The gallery: what it shows, and what its buttons do with the store. An artwork's work goes on a
/// queue of its own; the screen is told when it is done.
@Observable
final class GalleryModel {
    /// The gallery kept while an artwork is open, a stack open staying so.
    static let shared = GalleryModel()

    /// The animated formats Share offers, after the others: the artwork opens into its animated
    /// export, and closes back to the gallery after.
    static let animatedFormats: [AnimatedFormat] = [.gif, .png, .mp4, .hevc]

    /// The native package selector is also the historical Settings dragFormat value. Its identity
    /// stays stable so an existing choice and the 3D package route do not change with the app's name.
    static let nativePackageFormat = "ProCraft"

    /// What Share offers, in order.
    static let shareFormats = [nativePackageFormat, "Procreate", "PSD", "PDF", "JPEG", "PNG", "TIFF"] + animatedFormats.map(\.title)

    /// The current name on screen, independent of the persisted format selector.
    static func formatTitle(_ format: String) -> String {
        format == nativePackageFormat ? tr("Menrva") : format
    }

    /// Several artworks shared as one PDF are named this, unless they are a stack's.
    static let groupName = tr("Artworks")

    private static let presetsKey = "canvasPresets"
    private static let customLastKey = "customCanvasLast"

    /// What the gallery, or the stack open, shows, as the store orders it.
    private(set) var entries: [GalleryEntry] = []
    private var earlierCopyListingOwner = GalleryEarlierCopyListing()
    var earlierCopyListing: UUID { earlierCopyListingOwner.id }

    private func publishGalleryEntries(_ shown: [GalleryEntry]) {
        retireDeletionReview(report: true)
        let retiredListing = earlierCopyListing
        openingOwner.retire(listing: retiredListing)
        if endedOpening?.listing == retiredListing { endedOpening = nil }
        OpenCanvas.shared.retireReviewedOpening(listing: retiredListing)
        entries = shown
        earlierCopyListingOwner.published()
    }

    /// The stack open: its folder and name.
    private(set) var openStack: (dir: String, name: String)?
    /// Goes up when artworks are saved, so thumbnails read again.
    private(set) var version = 0
    /// What a toast says.
    var message: String?
    /// The New canvas list under the screen's size.
    private(set) var presets: [CanvasPreset]
    /// Custom Canvas is open, on `editingPreset` (its place in the list) or a new preset.
    private(set) var customOpen = false
    private(set) var editingPreset: Int?
    private(set) var exportShown: ProgressShown?
    private(set) var importShown: ProgressShown?
    /// An artwork whose opening closed the app last time, asked about before it opens again, and the
    /// animated export it was being opened for.
    private(set) var endedOpening: GalleryOpeningQuestion?
    private var openingVisit = UUID()
    private var openingOwner = CanvasOpeningOwner()
    /// An artwork is being read to open, off the main thread.
    var loadingArtwork: Bool { openingOwner.current != nil }

    func openingRouteCurrent(_ route: GalleryOpeningRoute) -> Bool {
        route.matches(visit: openingVisit, listing: earlierCopyListing)
    }

    func canPublish(_ origin: OpenArtworkOrigin) -> Bool {
        origin.canPublish(visit: openingVisit, listing: earlierCopyListing, store: Gallery.store)
    }
    private(set) var earlierCopyBusy = false
    private var deletionOwner = GalleryDeletionOwner()
    private(set) var deletionQuestion: GalleryDeletionQuestion?
    var deletionReviewing: Bool { deletionOwner.pending != nil }

    /// Where each thumbnail is on the screen, for what rises from it.
    @ObservationIgnored var thumbAt: [String: CGRect] = [:]
    /// Where each cell showing is on the window, the grid itself, and a stack's way back: where a
    /// drag lands.
    @ObservationIgnored var cellAt: [String: CGRect] = [:]
    /// Where each stack opened was, for its artworks to fly out of and back into.
    @ObservationIgnored private var stackPlaces: [String: CGRect] = [:]
    /// A stack just opened: where its cell was, for its artworks to fly out of.
    private(set) var flyOutOf: CGRect?
    /// A stack just left: its artworks where they were, flying back into its cell.
    private(set) var flyingBack: (cells: [(artwork: GalleryArtwork, at: CGRect)], to: CGRect)?
    /// Goes up each time a stack is left, for what grows the gallery back.
    private(set) var leftStack = 0
    /// The artwork pressed, shrunk, or lifted when held.
    var pressed: String?
    var lifted: String?
    @ObservationIgnored var gridAt = CGRect.zero
    /// The first artwork or stack the grid shows, kept while an artwork is open: back from it the
    /// gallery is where it was.
    @ObservationIgnored var scrolledTo: String?
    @ObservationIgnored var backAt = CGRect.zero
    @ObservationIgnored var onOpen: (OpenArtwork) -> Void = { _ in }

    @ObservationIgnored private let work = DispatchQueue(label: "gallery", qos: .userInitiated)
    /// Where an artwork is read to open: not behind an export or import under way.
    @ObservationIgnored private let opener = DispatchQueue(label: tr("gallery open"), qos: .userInitiated)
    @ObservationIgnored private var cancelled = false
    @ObservationIgnored private var creep: Timer?

    init() {
        presets = presetsFromJson(saved: UserDefaults.standard.string(forKey: Self.presetsKey))
    }

    /// The artworks showing, not those in stacks.
    var artworks: [GalleryArtwork] {
        entries.compactMap {
            if case let .artwork(artwork) = $0 {
                return artwork
            }
            return nil
        }
    }

    private var folder: String? {
        openStack?.dir
    }

    func reload() {
        publishGalleryEntries(Gallery.store.list(folder: folder))
        // On iPad an emptied stack closes; Pocket keeps it, unless the stack itself is gone.
        if let opened = openStack, entries.isEmpty {
            var directory = ObjCBool(false)
            if !MenrvaEdition.isPocket ||
                !FileManager.default.fileExists(atPath: opened.dir, isDirectory: &directory) || !directory.boolValue {
                openStack = nil
                publishGalleryEntries(Gallery.store.list(folder: nil))
            }
        }
        // the home screen's widget shows the artwork worked on last
        RecentArtwork.refresh()
    }

    func artworkSaved() {
        reload()
        version += 1
    }

    /// The gallery shows: what a plugin brings in from its folder comes in, off the main thread, and
    /// the gallery is read again if anything came; a folder out of reach is told once. With no plugin
    /// bringing anything in, nothing happens.
    func bringIn() {
        work.async { [weak self] in
            // (bringing an artwork in goes deep into the core)
            let brought = onBigStack { PluginsModel.shared.store.galleryOpened(store: Gallery.store) }
            // artworks kept that the gallery can't show (a newer version's, or damaged), told once
            let unreadable = Gallery.store.takeUnreadableSaid()
            DispatchQueue.main.async {
                guard let self else { return }
                if brought.added + brought.updated + brought.copies > 0 {
                    self.artworkSaved()
                }
                let told = [brought.notice, unreadable].compactMap { $0 }
                if !told.isEmpty {
                    self.message = told.joined(separator: "\n\n")
                }
            }
        }
    }

    /// Runs `change` on the store off the main thread, the gallery read again after it.
    private func changing(_ change: @escaping () -> Void) {
        work.async { [weak self] in
            change()
            DispatchQueue.main.async { self?.reload() }
        }
    }

    func showStack(_ dir: String?, name: String = "") {
        if let dir, openStack == nil, let at = cellAt[dir] {
            stackPlaces[dir] = at
            flyOutOf = at
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in self?.flyOutOf = nil }
        } else if dir == nil, let open = openStack, let to = stackPlaces[open.dir] {
            let cells = artworks.compactMap { a in cellAt[a.dir].map { (artwork: a, at: $0) } }
            flyingBack = (cells, to)
            leftStack += 1
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in self?.flyingBack = nil }
        }
        if MenrvaEdition.isPocket {
            // Old route's hit boxes are not the newly opened stack's geometry.
            thumbAt.removeAll()
            cellAt.removeAll()
            gridAt = .zero
            backAt = .zero
        }
        let retiredVisit = openingVisit
        openingVisit = UUID()
        openingOwner.retire(visit: retiredVisit)
        if endedOpening?.visit == retiredVisit { endedOpening = nil }
        OpenCanvas.shared.retireReviewedOpening(visit: retiredVisit)
        openStack = dir.map { ($0, name) }
        reload()
    }

    /// `entry` dragged to `to` in the gallery or stack showing (its place in the list without it),
    /// out of its stack if it was in one.
    func move(_ entry: GalleryEntry, to: Int) {
        // at once, so the cells move as the finger lifts
        var shown = entries.filter { $0.dir != entry.dir }
        shown.insert(entry, at: min(max(to, 0), shown.count))
        publishGalleryEntries(shown)
        let into = folder ?? Gallery.store.root()
        changing { Gallery.store.moveEntry(dir: entry.dir, to: Int64(to), into: into) }
    }

    /// `entry` taken out of the stack open to the gallery's front (let go on the way back).
    func takeOutOfStack(_ entry: GalleryEntry) {
        guard openStack != nil else { return }
        let root = Gallery.store.root()
        changing { Gallery.store.moveEntry(dir: entry.dir, to: 0, into: root) }
    }

    /// An artwork dropped onto `onto` in the gallery: with an artwork it makes a stack, this one
    /// first; a stack takes it in first.
    func put(_ a: GalleryArtwork, onto: GalleryEntry) {
        guard openStack == nil, a.dir != onto.dir else { return }
        changing { Gallery.store.putOnto(dir: a.dir, onto: onto.dir) }
    }

    /// Puts artworks the gallery can't show in a stack of their own, after the save of any artwork
    /// just left: a folder being written isn't lost.
    @MainActor
    func recoverLost() async {
        while Gallery.closingSaves > 0 {
            try? await Task.sleep(for: .milliseconds(100))
        }
        await withCheckedContinuation { done in
            work.async {
                _ = Gallery.store.recoverLostArtworks()
                done.resume()
            }
        }
        artworkSaved()
    }

    func stack(_ list: [GalleryArtwork]) {
        guard list.count >= 2, openStack == nil else { return }
        changing { _ = Gallery.store.stack(dirs: list.map(\.dir)) }
    }

    /// What Select's actions act on of the entries `picked` (by folder): a stack picked whole.
    func pick(_ picked: Set<String>) -> GalleryPick {
        galleryPick(entries: entries, picked: Array(picked), inStack: openStack != nil)
    }

    /// Select's picked entries (by folder) put together in one stack where the first was: the first
    /// stack picked takes in the rest, keeping its name; with none picked, a new stack.
    func stackPicked(_ dirs: [String]) {
        guard dirs.count >= 2, openStack == nil else { return }
        changing { _ = Gallery.store.stackPicked(dirs: dirs) }
    }

    /// Capture only the rows of the actual displayed list, including each
    /// stack's complete physical membership, before asking for confirmation.
    func reviewDeletion(_ dirs: Set<String>, listing: UUID, host: UUID, selected: Bool = false, namedArtwork: Bool = false) {
        guard listing == earlierCopyListing, !dirs.isEmpty, !loadingArtwork,
              !OpenCanvas.shared.opening, OpenCanvas.shared.model == nil, !earlierCopyBusy
        else { return }
        let shown = entries.filter { dirs.contains($0.dir) }
        guard shown.count == dirs.count else {
            message = tr("The selected artworks changed. Select them again.")
            return
        }
        guard let ticket = deletionOwner.begin(listing: listing, host: host) else { return }
        let pick = galleryPick(entries: shown, picked: shown.map(\.dir), inStack: openStack != nil)
        let title: String
        if namedArtwork, shown.count == 1, case let .artwork(artwork) = shown[0] {
            title = tr("Delete “{0}”?", artwork.displayName)
        } else {
            title = pick.deleteTitle
        }
        work.async { [weak self] in
            let reviews = onBigStack { Self.reviewDeletionRows(shown, store: Gallery.store) }
            DispatchQueue.main.async {
                guard let self, self.deletionOwner.pending == ticket else { return }
                let current = !self.loadingArtwork && !OpenCanvas.shared.opening && OpenCanvas.shared.model == nil
                if self.deletionOwner.accept(ticket, listing: self.earlierCopyListing, reviewed: current && reviews != nil),
                   let reviews {
                    self.deletionQuestion = GalleryDeletionQuestion(
                        ticket: ticket, title: title, message: pick.deleteMessage, selected: selected, reviews: reviews
                    )
                } else {
                    self.message = tr("Some items changed or couldn't be checked. Select them again before deleting.")
                }
            }
        }
    }

    static func reviewDeletionRows(_ shown: [GalleryEntry], store: ArtworkStore) -> [GalleryMobilePick]? {
        guard !shown.isEmpty else { return nil }
        var reviews: [GalleryMobilePick] = []
        for entry in shown {
            guard let review = store.captureMobileGalleryPick(entry: entry) else { return nil }
            reviews.append(review)
        }
        return reviews
    }

    /// Preflight every row before any mutation. Then the native deletion
    /// rechecks its own saved identities/membership before moving that row
    /// out of the Gallery. This is not an atomic multi-row deletion.
    static func deleteReviewedRows(_ reviews: [GalleryMobilePick], store: ArtworkStore) -> GalleryDeletionOutcome {
        guard !reviews.isEmpty, reviews.allSatisfy({ store.mobileGalleryPickCurrent(pick: $0) }) else { return .changed }
        var all = true
        for review in reviews {
            if !store.deleteMobileGalleryPick(pick: review) { all = false }
        }
        return all ? .deleted : .incomplete
    }

    func cancelDeletion(_ question: GalleryDeletionQuestion) {
        if deletionOwner.cancel(question.ticket) { deletionQuestion = nil }
    }

    func retireDeletionReview(host: UUID? = nil, report: Bool = false) {
        guard deletionOwner.retire(host: host) else { return }
        deletionQuestion = nil
        if report { message = tr("The selected artworks changed. Select them again.") }
    }

    /// An exact, one-use modal choice. Its native receipts are retained by
    /// the accepted worker; no path-only re-admission occurs at confirmation.
    @discardableResult
    func confirmDeletion(_ question: GalleryDeletionQuestion) -> Bool {
        guard let accepted = deletionQuestion, accepted.ticket == question.ticket else { return false }
        deletionQuestion = nil
        guard deletionOwner.consume(accepted.ticket, listing: earlierCopyListing), !loadingArtwork,
              !OpenCanvas.shared.opening, OpenCanvas.shared.model == nil
        else {
            message = tr("The selected artworks changed. Select them again.")
            return false
        }
        changing { [weak self] in
            let outcome = onBigStack { Self.deleteReviewedRows(accepted.reviews, store: Gallery.store) }
            DispatchQueue.main.async {
                switch outcome {
                case .changed: self?.message = tr("Some items changed or couldn't be checked. Select them again before deleting.")
                case .incomplete: self?.message = tr("Couldn't be deleted")
                case .deleted: break
                }
            }
        }
        return true
    }

    /// Each of the entries in `dirs` duplicated right after itself, a stack with a copy of each of
    /// its artworks.
    func duplicate(dirs: [String]) {
        changing { dirs.forEach { _ = Gallery.store.duplicate(dir: $0) } }
    }

    func renameStack(_ dir: String, _ name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        if openStack?.dir == dir {
            openStack = (dir, trimmed.isEmpty ? tr("Stack") : trimmed)
        }
        changing { Gallery.store.renameStack(dir: dir, name: name) }
    }

    func duplicate(_ a: GalleryArtwork) {
        changing { _ = Gallery.store.duplicate(dir: a.dir) }
    }

    private func canCopyEarlier(_ a: GalleryArtwork, listing: UUID) -> Bool {
        !earlierCopyBusy && !loadingArtwork && !OpenCanvas.shared.opening &&
            OpenCanvas.shared.model == nil && Gallery.closingSaves == 0 &&
            earlierCopyListingOwner.owns(a, listing: listing, artworks: artworks)
    }

    func checkEarlierCopy(_ a: GalleryArtwork, listing: UUID, ready: @escaping (GalleryEarlierCopyQuestion) -> Void) {
        guard canCopyEarlier(a, listing: listing) else { return }
        earlierCopyBusy = true
        work.async { [weak self] in
            let review = onBigStack { Gallery.store.captureMobileEarlierCopy(shown: a) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.earlierCopyBusy = false
                guard self.canCopyEarlier(a, listing: listing) else { return }
                if let review { ready(GalleryEarlierCopyQuestion(listing: listing, artwork: a, review: review)) }
                else { self.message = tr("No complete earlier version could be verified. Earlier copies currently support ordinary 2D artwork up to 1024 × 1024 pixels, 128 layers and 256 MiB. The artwork was not changed.") }
            }
        }
    }

    func copyEarlierVersion(_ question: GalleryEarlierCopyQuestion) {
        guard canCopyEarlier(question.artwork, listing: question.listing) else {
            message = tr("The selected artworks changed. Select them again.")
            return
        }
        earlierCopyBusy = true
        work.async { [weak self] in
            let copied = onBigStack { Gallery.store.copyMobileEarlierVersion(review: question.review) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.earlierCopyBusy = false
                self.artworkSaved()
                self.message = !copied
                    ? tr("The earlier version could not be safely copied. The artwork was not changed.")
                    : tr("Earlier version copied as a separate artwork.")
            }
        }
    }

    func rename(_ a: GalleryArtwork, _ name: String) {
        guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        changing { Gallery.store.rename(dir: a.dir, name: name) }
    }

    /// Opens artwork `a`; for `animated`, into that animated export alone, closing back to the
    /// gallery after. One whose opening ended the app last time (stopped for memory, or crashed) is
    /// asked about first (`endedOpening`) unless opened `anyway`, so it can't take the app down each
    /// time it is picked.
    func open(_ a: GalleryArtwork, animated: AnimatedFormat? = nil, anyway: Bool = false,
              listing: UUID? = nil, reviewed: GalleryMobileOpen? = nil) {
        guard !loadingArtwork, !OpenCanvas.shared.opening, OpenCanvas.shared.model == nil, !earlierCopyBusy else { return }
        if let listing, !earlierCopyListingOwner.owns(a, listing: listing, artworks: artworks) { return }
        let route = GalleryOpeningRoute(visit: openingVisit, listing: listing)
        guard let ticket = openingOwner.begin(route: route) else { return }
        opener.async { [weak self] in
            let receipt = reviewed ?? onBigStack { Gallery.store.captureMobileOpen(shown: a) }
            let valid = receipt?.artwork().dir == a.dir
            let ended = valid && !anyway && openingEndedApp(dir: a.dir)
            var session: CanvasSession?
            if valid, !ended, let receipt {
                session = onBigStack { () -> CanvasSession? in
                    guard let session = try? Gallery.store.openMobileReviewed(review: receipt) else { return nil }
                    if session.pluginKind() != nil {
                        _ = session.openPluginArtwork(plugins: PluginsModel.shared.store)
                    }
                    guard Gallery.store.mobileOpenCurrent(review: receipt) else {
                        session.releaseCanvas()
                        return nil
                    }
                    return session
                }
            }
            DispatchQueue.main.async {
                guard let self else { session?.releaseCanvas(); return }
                guard self.openingOwner.consume(ticket), self.openingRouteCurrent(route),
                      OpenCanvas.shared.model == nil, !OpenCanvas.shared.opening else {
                    session?.releaseCanvas()
                    return
                }
                if ended, let receipt {
                    self.endedOpening = GalleryOpeningQuestion(artwork: a, animated: animated, listing: route.listing, visit: route.visit, review: receipt)
                } else if let session, let receipt {
                    self.onOpen(OpenArtwork(session: session, dir: a.dir, animated: animated,
                        origin: .reviewed(review: receipt, route: route)))
                } else {
                    session?.releaseCanvas()
                    self.message = tr("This artwork can't be opened.")
                }
            }
        }
    }

    /// The artwork asked about opened after all; the exact old receipt
    /// remains the authority, not the artwork now found at its name.
    func openAnyway(_ question: GalleryOpeningQuestion) {
        guard endedOpening?.id == question.id else { return }
        endedOpening = nil
        guard openingVisit == question.visit else { return }
        open(question.artwork, animated: question.animated, anyway: true,
             listing: question.listing, reviewed: question.review)
    }

    func keepClosed(_ question: GalleryOpeningQuestion) {
        if endedOpening?.id == question.id { endedOpening = nil }
    }

    /// Widget lookup is one accepted operation, before any asynchronous read.
    func openMostRecent() {
        guard !loadingArtwork, !OpenCanvas.shared.opening, OpenCanvas.shared.model == nil, !earlierCopyBusy else { return }
        let route = GalleryOpeningRoute(visit: openingVisit, listing: nil)
        guard let ticket = openingOwner.begin(route: route) else { return }
        opener.async { [weak self] in
            let review = Gallery.store.captureMobileRecentOpen()
            DispatchQueue.main.async {
                guard let self, self.openingOwner.consume(ticket), self.openingRouteCurrent(route), let review else { return }
                self.open(review.artwork(), reviewed: review)
            }
        }
    }

    // MARK: new canvases

    /// A new artwork of `width` x `height` pixels (the screen's size), in Display P3.
    func newCanvas(width: UInt32, height: UInt32) {
        let session = CanvasSession(width: max(width, 1), height: max(height, 1))
        session.madeWithScreenTurned(turns: Self.screenTurns())
        _ = session.setNewProfile(name: p3Name)
        onOpen(OpenArtwork(session: session, dir: Gallery.store.newFolder(folder: folder)))
    }

    /// A new artwork of a plugin's `kind` (`<id>.<key>`), `width` x `height` pixels (the screen's
    /// size), in Display P3, its plugin keeping it: made off the main thread, as the plugin's code
    /// runs to make it.
    func newCanvas(width: UInt32, height: UInt32, kind: String) {
        let folder = folder
        let turns = Self.screenTurns()
        let plugins = PluginsModel.shared.store
        work.async { [weak self] in
            let (session, made) = onBigStack {
                let session = CanvasSession(width: max(width, 1), height: max(height, 1))
                session.madeWithScreenTurned(turns: turns)
                _ = session.setNewProfile(name: p3Name)
                let canvas = plugins.openCanvas(kind: kind, width: max(width, 1), height: max(height, 1), data: nil)
                return (session, canvas.map { session.attachPluginCanvas(kind: kind, canvas: $0) } == true)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                if made {
                    self.onOpen(OpenArtwork(session: session, dir: Gallery.store.newFolder(folder: folder)))
                } else {
                    self.message = tr("The plugin couldn't make this artwork.")
                }
            }
        }
    }

    /// A new artwork made as preset `p` says.
    func newCanvas(_ p: CanvasPreset) {
        let rgb = [(p.background >> 16) & 255, (p.background >> 8) & 255, p.background & 255].map { Float($0) / 255 }
        let session = CanvasSession.newCustomUntitled(
            width: presetWidth(preset: p), height: presetHeight(preset: p), dpi: p.dpi, background: rgb,
            backgroundVisible: !p.backgroundHidden
        )
        session.madeWithScreenTurned(turns: Self.screenTurns())
        _ = session.setNewProfile(name: p.profile)
        let dir = Gallery.store.newFolder(folder: folder)
        ArtworkTimeLapse(dir: dir).settings = TimeLapseSettings(
            resolution: p.timeLapseResolution, quality: p.timeLapseQuality, hevc: p.timeLapseHevc
        )
        onOpen(OpenArtwork(session: session, dir: dir))
    }

    /// How far (quarter turns clockwise) the screen is turned from upright now: a new canvas is
    /// made so (its brushes' shapes lie as the upright screen has them).
    private static func screenTurns() -> UInt32 {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        switch scene?.interfaceOrientation {
        case .landscapeRight: return 3
        case .landscapeLeft: return 1
        case .portraitUpsideDown: return 2
        default: return 0
        }
    }

    private func savePresets(_ list: [CanvasPreset]) {
        presets = list
        UserDefaults.standard.set(presetsJson(presets: list), forKey: Self.presetsKey)
    }

    func openCustom(_ index: Int? = nil) {
        editingPreset = index.flatMap { presets.indices.contains($0) ? $0 : nil }
        customOpen = true
    }

    func closeCustom() {
        customOpen = false
        editingPreset = nil
    }

    /// Custom Canvas's Done: an edited preset is saved in its place; a new one goes at the end of
    /// the list and is made into an artwork. True if an artwork was made.
    func finishCustom(_ p: CanvasPreset) -> Bool {
        let index = editingPreset
        closeCustom()
        if let index, presets.indices.contains(index) {
            var list = presets
            list[index] = p
            savePresets(list)
            return false
        }
        savePresets(presets + [p])
        // the next new one opens as this one is
        UserDefaults.standard.set(customCanvasKept(made: p), forKey: Self.customLastKey)
        newCanvas(p)
        return true
    }

    /// What Custom Canvas opens with for a new canvas: the size, DPI and profile of the last made
    /// there (the shared core decides).
    func customStart() -> CanvasPreset {
        customCanvasStart(kept: UserDefaults.standard.string(forKey: Self.customLastKey))
    }

    func deletePreset(_ i: Int) {
        guard presets.indices.contains(i) else { return }
        var list = presets
        list.remove(at: i)
        savePresets(list)
    }

    // MARK: pictures

    /// Straight RGBA pixels, at most `maxPicture` on a side, in Display P3 (`p3`) or sRGB; not said,
    /// in Display P3 if the picture is, else sRGB.
    static func decode(_ data: Data, p3 wanted: Bool? = nil) -> (image: ThumbnailImage, p3: Bool)? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPicture,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        guard let picture = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        let width = picture.width
        let height = picture.height
        let named = picture.colorSpace?.name.map { $0 as String }
        let p3 = wanted ?? (named?.contains("P3") == true)
        guard let space = CGColorSpace(name: p3 ? CGColorSpace.displayP3 : CGColorSpace.sRGB) else { return nil }
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        let drawn: Bool = pixels.withUnsafeMutableBytes { bytes in
            guard let context = CGContext(
                data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
                bytesPerRow: width * 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            context.draw(picture, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return nil }
        // a bitmap holds them premultiplied: the core takes them straight
        for i in stride(from: 0, to: pixels.count, by: 4) {
            let alpha = Int(pixels[i + 3])
            guard alpha != 0, alpha != 255 else { continue }
            for k in 0 ..< 3 {
                pixels[i + k] = UInt8(min(255, (Int(pixels[i + k]) * 255 + alpha / 2) / alpha))
            }
        }
        return (ThumbnailImage(width: UInt32(width), height: UInt32(height), rgba: Data(pixels)), p3)
    }

    private static func session(of data: Data, title: String?) -> CanvasSession? {
        guard let decoded = decode(data) else { return nil }
        let session = title.map { CanvasSession.fromImage(image: decoded.image, name: $0) }
            ?? CanvasSession.fromImageUntitled(image: decoded.image)
        if decoded.p3 {
            _ = session.setNewProfile(name: p3Name)
        }
        return session
    }

    /// A picture on the system's clipboard as the New canvas list's Clipboard row offers it: its size
    /// as an artwork (a big one fitted as a picture coming in is) and whether it is in Display P3.
    struct ClipboardPicture {
        let image: UIImage
        let width: Int
        let height: Int
        let p3: Bool
    }

    /// The picture on the system's clipboard, if it holds one (read only when it says it does).
    static func clipboardPicture() -> ClipboardPicture? {
        let board = UIPasteboard.general
        guard board.hasImages, let image = board.image, let picture = image.cgImage else { return nil }
        let (width, height) = comingIn(width: picture.width, height: picture.height)
        let p3 = picture.colorSpace?.name.map { ($0 as String).contains("P3") } ?? false
        return ClipboardPicture(image: image, width: width, height: height, p3: p3)
    }

    /// A picture's size as it comes in: fitted within `maxPicture` on its longer side.
    static func comingIn(width: Int, height: Int) -> (Int, Int) {
        let longer = max(width, height)
        guard longer > maxPicture else { return (max(width, 1), max(height, 1)) }
        let k = Double(maxPicture) / Double(longer)
        return (max(Int((Double(width) * k).rounded()), 1), max(Int((Double(height) * k).rounded()), 1))
    }

    /// A picture from Photos as a new canvas.
    func newFromPicture(_ data: Data?) {
        newFromPicture(data, at: folder)
    }

    /// Pocket captures the destination before Photos' asynchronous transfer finishes.
    func newFromPicture(_ data: Data?, at destination: String?) {
        guard let data else {
            message = tr("This picture can't be opened.")
            return
        }
        let destination = Gallery.store.captureNewArtworkDestination(folder: destination)
        work.async { [weak self] in
            guard let reservation = GalleryImportReservation(destination: destination) else {
                DispatchQueue.main.async { self?.message = tr("This picture can't be opened.") }
                return
            }
            let session = onBigStack { Self.session(of: data, title: nil) }
            guard let session, let dir = reservation.path() else {
                session?.releaseCanvas()
                reservation.finish()
                DispatchQueue.main.async { self?.message = tr("This picture can't be opened.") }
                return
            }
            DispatchQueue.main.async {
                guard let self, reservation.path() == dir else {
                    session.releaseCanvas()
                    DispatchQueue.global(qos: .userInitiated).async { reservation.finish() }
                    self?.message = tr("This picture can't be opened.")
                    return
                }
                reservation.keepLiveCanvas()
                reservation.finish()
                self.onOpen(OpenArtwork(session: session, dir: dir))
            }
        }
    }

    // MARK: bringing files in

    /// Files from elsewhere into the gallery, one after another; one artwork alone is opened. A
    /// model among them takes the rest as the files picked with it (an OBJ's material file and the
    /// images it maps). The copies the picker made of `picked` files go once they are brought in.
    func importFiles(_ urls: [URL], picked: Bool = false) {
        guard !urls.isEmpty else { return }
        guard importShown == nil, exportShown == nil else {
            // The system owns no in-place files here when picked is true: release only
            // its app temporary copies, after any previous work on the serial queue.
            if MenrvaEdition.isPocket, picked { work.async { urls.forEach { $0.dropPickedCopy() } } }
            ImportProblem.tell(tr("Another import or an export is still under way. Try again once it has finished."))
            return
        }
        cancelled = false
        // The exact original named container (or root) stays with this
        // batch. No later stack selection can redirect a decoded artwork.
        let destination = Gallery.store.captureNewArtworkDestination(folder: folder)
        let route = GalleryOpeningRoute(visit: openingVisit, listing: nil)
        let models = urls.filter { Self.isModel($0.lastPathComponent) }
        let only = models.isEmpty ? urls.count == 1 : models.count == 1
        let kinds = urls.map { "." + $0.pathExtension.lowercased() }.joined(separator: ", ")
        AppLog.info("import", "bringing in \(urls.count) file(s) into the gallery: \(kinds)")
        work.async { [weak self] in
            let companions: [ModelFile] = models.isEmpty ? [] : urls.filter { !models.contains($0) }.compactMap { url in
                url.readPicked().map { ModelFile(name: url.lastPathComponent, bytes: $0) }
            }
            for url in models.isEmpty ? urls : models {
                guard let self, !self.cancelled else { break }
                onBigStack { self.importOne(url, destination: destination, route: route, open: only, companions: companions) }
            }
            if picked {
                urls.forEach { $0.dropPickedCopy() }
            }
            DispatchQueue.main.async {
                self?.creep?.invalidate()
                self?.reload()
            }
        }
    }

    /// A file another app opened here, brought in as Import's; the system's copy goes after it.
    func importOpened(_ url: URL) {
        importFiles([url])
        guard url.pathComponents.contains("Inbox") else { return }
        work.async { try? FileManager.default.removeItem(at: url) }
    }

    /// Files dropped on the gallery, brought in as Import's; the copies in `folder` go after them.
    func importDropped(_ urls: [URL], from folder: URL) {
        importFiles(urls)
        work.async { try? FileManager.default.removeItem(at: folder) }
    }

    /// Cancel takes the card away; already published artwork is retained.
    func cancelImport() {
        cancelled = true
        importShown = nil
    }

    private func showCard(_ name: String, from: Float) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.creep?.invalidate()
            var shown = from
            self.importShown = ProgressShown(progress: shown, detail: name)
            self.creep = Timer.scheduledTimer(withTimeInterval: cardPoll, repeats: true) { [weak self] _ in
                guard let self, !self.cancelled else { return }
                shown += (creepTo - shown) * creepStep
                self.importShown = ProgressShown(progress: shown, detail: name)
            }
        }
    }

    /// Whether a file named `name` is a model the gallery's Import opens to paint on.
    private static func isModel(_ name: String) -> Bool {
        let lower = name.lowercased()
        return modelExtensions.contains { lower.hasSuffix(".\($0)") }
    }

    private func importOne(_ url: URL, destination: GalleryCreationDestination?, route: GalleryOpeningRoute, open: Bool, companions: [ModelFile] = []) {
        let name = url.lastPathComponent
        showCard(name, from: 0)
        let scoped = url.startAccessingSecurityScopedResource()
        defer {
            if scoped {
                url.stopAccessingSecurityScopedResource()
            }
        }
        // a copy of its own: what reads it may want a path, and the picker's goes away
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("import-\(UUID().uuidString)-\(name)")
        defer { try? FileManager.default.removeItem(at: copy) }
        do {
            try FileManager.default.copyItem(at: url, to: copy)
        } catch {
            // the device full says so, rather than that the file is wrong
            let full = (error as? CocoaError)?.code == .fileWriteOutOfSpace
            let said = full ? tr("There isn't enough room on this device to import this file.") : tr("This file couldn't be read.")
            let access = scoped ? "access started" : "no access to start"
            finishImport(.failed(said, reason: "\(ImportProblem.reason(error)); \(access)"), name: name, destination: destination, route: route, open: open)
            return
        }
        showCard(name, from: copyShare)
        let outcome = read(copy, name: name, destination: destination, companions: companions)
        finishImport(outcome, name: name, destination: destination, route: route, open: open)
    }

    /// What the card and the gallery do with what a file made; waits for the check to show.
    private func finishImport(_ outcome: Imported, name: String, destination: GalleryCreationDestination?, route: GalleryOpeningRoute, open: Bool) {
        var toOpen: OpenArtwork?
        var toOpenReview: GalleryMobileOpen?
        var said: String?
        var failed: (said: String, reason: String?)?
        let kind = ".\((name as NSString).pathExtension.lowercased())"
        switch outcome {
        case let .said(text):
            // an import cancelled says nothing
            said = cancelled ? nil : text
        case let .failed(text, reason):
            if !cancelled {
                failed = (text, reason)
            }
        case let .made(review):
            // Publication is complete, not permission to delete a saved
            // (or substituted) artwork on a late Cancel.
            if !cancelled, open { toOpenReview = review }
        case let .picture(session):
            guard !cancelled else {
                session.releaseCanvas()
                break
            }
            guard let reservation = GalleryImportReservation(destination: destination) else {
                session.releaseCanvas()
                failed = (tr("This picture couldn't be kept in the gallery."), nil)
                break
            }
            defer { reservation.finish() }
            guard let dir = reservation.path() else {
                session.releaseCanvas()
                failed = (tr("This picture couldn't be kept in the gallery."), nil)
                break
            }
            if open {
                reservation.keepLiveCanvas()
                toOpen = OpenArtwork(session: session, dir: dir)
            } else {
                defer { session.releaseCanvas() }
                do {
                    try session.save(dir: dir)
                    if reservation.publication() == nil {
                        failed = (tr("This picture couldn't be kept in the gallery."), nil)
                    }
                } catch {
                    failed = (tr("This picture couldn't be kept in the gallery."), ImportProblem.reason(error))
                }
            }
        }
        if let failed {
            ImportProblem.tell("\(name): \(failed.said)", reason: failed.reason)
        } else if !cancelled {
            AppLog.info("import", "a \(kind) file brought in")
        }
        let wasCancelled = cancelled
        let ended = said != nil || failed != nil
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.creep?.invalidate()
            if ended {
                if let said {
                    self.message = said
                }
                self.importShown = nil
            } else if !wasCancelled {
                self.importShown = ProgressShown(progress: 1, done: true, detail: name)
            }
        }
        if !ended, !wasCancelled {
            Thread.sleep(forTimeInterval: doneShown)
        }
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.importShown = nil
            self.reload()
            if let toOpenReview, !wasCancelled, !self.cancelled, self.openingRouteCurrent(route) {
                self.open(toOpenReview.artwork(), reviewed: toOpenReview)
            } else if let toOpen {
                self.onOpen(toOpen)
            }
        }
    }

    /// Reads the file at `copy`, called `name`: what it is is told by its first bytes, and a zip by
    /// the names it holds.
    private func read(_ copy: URL, name: String, destination: GalleryCreationDestination?, companions: [ModelFile] = []) -> Imported {
        let handle = try? FileHandle(forReadingFrom: copy)
        let head = (try? handle?.read(upToCount: 4)) ?? Data()
        try? handle?.close()
        let title = (name as NSString).deletingPathExtension.trimmingCharacters(in: .whitespaces)
        let lower = name.lowercased()
        let tag = String(decoding: head, as: UTF8.self)
        // another program's palette
        let foreign = tag == "ASEF" || lower.hasSuffix(".aco")
        let zip = head.starts(with: [0x50, 0x4B])
        let kind = zip ? zipFileKind(path: copy.path) : nil
        if kind == .brushes || otherBrushExtensions.contains(where: { lower.hasSuffix(".\($0)") }) {
            return addBrushes(copy, name: name, ours: kind == .brushes)
        }
        if foreign || kind == .swatches {
            guard let bytes = try? Data(contentsOf: copy),
                  CanvasModel.paletteStore.importFile(bytes: bytes, fileName: name) else {
                return .failed(tr("This palette can't be read."))
            }
            return .said(tr("Palette added."))
        }
        if Self.isModel(name) {
            return bringModel(copy, name: name, files: companions)
        }
        // a model's artwork, whole
        if kind == .modelArtwork {
            guard let reservation = GalleryImportReservation(destination: destination) else {
                return .failed(tr("This file can't be opened."))
            }
            defer { reservation.finish() }
            guard reservation.unpackModel(copy), let review = reservation.publication() else {
                return .failed(tr("This file can't be opened."))
            }
            return .made(review)
        }
        // a model zipped with its material file and images (as a folder of them)
        if case let .model(inside) = kind {
            let named = ((inside as NSString).lastPathComponent as NSString).deletingPathExtension
            return bringModel(copy, name: lower.hasSuffix(".zip") ? name : name + ".zip", title: named)
        }
        if tag == "8BPS" {
            return bringPsd(copy, title: title, destination: destination)
        }
        if tag == "%PDF" {
            return bringPdf(copy, title: title, destination: destination)
        }
        if zip {
            // An artwork as early versions shared it, else a package.
            // A failed partial archive is not an empty package destination.
            guard let reservation = GalleryImportReservation(destination: destination) else {
                return .failed(tr("This file can't be opened."))
            }
            defer { reservation.finish() }
            if reservation.unpackLegacy(copy) {
                guard let review = reservation.publication() else { return .failed(tr("This file can't be opened.")) }
                return .made(review)
            }
            guard !cancelled, reservation.path() != nil else { return .failed(tr("This file can't be opened.")) }
            return bringPackage(copy, reservation: reservation)
        }
        let data: Data
        do {
            data = try Data(contentsOf: copy)
        } catch {
            return .failed(tr("This file couldn't be read."), reason: ImportProblem.reason(error))
        }
        guard let session = Self.session(of: data, title: title.isEmpty ? nil : title) else {
            // its first bytes, when they are letters, say what it may be
            let plain = !tag.isEmpty && tag.unicodeScalars.allSatisfy { $0.value >= 0x20 && $0.value < 0x7F }
            let begins = plain ? " (it begins \"\(tag)\")" : ""
            return .failed(tr("This file can't be opened."), reason: tr("not a picture, an artwork, a PSD, a PDF, brushes or a palette{0}", begins))
        }
        return .picture(session)
    }

    /// A new artwork painting on the model in `copy` (named `name`: OBJ, USDZ or USDC, or a zip
    /// holding one with its files), with the `files` picked along with it; named `title`, else
    /// after the file. The images it brings go into its texture sets.
    private func bringModel(_ copy: URL, name: String, files: [ModelFile] = [], title: String? = nil) -> Imported {
        let bytes: Data
        do {
            bytes = try Data(contentsOf: copy)
        } catch {
            return .failed(tr("This model couldn't be read."), reason: ImportProblem.reason(error))
        }
        let artwork = (title ?? (name as NSString).deletingPathExtension).trimmingCharacters(in: .whitespaces)
        do {
            let session = try CanvasSession.openModel(
                file: bytes, fileName: name, files: files, name: artwork, textureSize: 0
            )
            _ = session.loadModelTextures()
            return .picture(session)
        } catch {
            return .failed(tr("This model can't be opened."), reason: ImportProblem.reason(error))
        }
    }

    /// Brushes wait as files for the next artwork opened, which has the library. Ours (a zip of
    /// them) are told by the names in it; another app's file is read to see that it holds any, a
    /// brush at a time (a set of gigabytes is never held whole), the card following and its Cancel
    /// stopping it. The file is moved, not read again, to wait.
    private func addBrushes(_ copy: URL, name: String, ours: Bool) -> Imported {
        if !ours {
            let reading = BrushFileReading()
            follow(reading, name: name)
            guard readBrushesFile(path: copy.path, fileName: name, reading: reading) != nil else {
                return .failed(reading.notice() ?? tr("This file has no brushes in it."))
            }
        }
        let to = Gallery.pendingBrushes.appendingPathComponent("\(UUID().uuidString)-\(name)")
        guard !cancelled, (try? FileManager.default.moveItem(at: copy, to: to)) != nil else {
            return .failed(tr("This file can't be opened."))
        }
        return .said(tr("Brushes added to the library."))
    }

    /// The card's pie following `reading` from where the copy left it, its Cancel stopping it,
    /// until the card is put away.
    private func follow(_ reading: BrushFileReading, name: String) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.creep?.invalidate()
            self.creep = Timer.scheduledTimer(withTimeInterval: cardPoll, repeats: true) { [weak self] _ in
                guard let self else { return }
                if self.cancelled {
                    reading.cancel()
                    return
                }
                self.importShown = ProgressShown(progress: copyShare + (1 - copyShare) * reading.progress(), detail: name)
            }
        }
    }

    private func bringPsd(_ copy: URL, title: String, destination: GalleryCreationDestination?) -> Imported {
        guard !cancelled, let reservation = GalleryImportReservation(destination: destination) else {
            return .failed(tr("This file can't be opened."))
        }
        defer { reservation.finish() }
        guard let dir = reservation.path() else { return .failed(tr("This file can't be opened.")) }
        let outcome = importPsd(path: copy.path, dir: dir, name: title)
        switch outcome {
        case .imported:
            guard let review = reservation.publication() else { return .failed(tr("This file can't be opened.")) }
            return .made(review)
        case let .tooManyLayers(most):
            return .failed(tr("This file has more layers than a canvas its size can hold ({0}).", most))
        case .tooLarge:
            return .failed(tr("This file's canvas is larger than this device can hold."))
        case .unsupported:
            return .failed(tr("This kind of PSD can't be opened."))
        case .unreadable:
            return .failed(tr("This file can't be opened."))
        }
    }

    /// An artwork file of ours, or a layered package.
    private func bringPackage(_ copy: URL, reservation: GalleryImportReservation) -> Imported {
        let session: CanvasSession
        do {
            session = try CanvasSession.openPackage(path: copy.path)
        } catch {
            return .failed(tr("This file can't be opened."), reason: ImportProblem.reason(error))
        }
        defer { session.releaseCanvas() }
        guard !cancelled, let dir = reservation.path() else { return .failed(tr("This artwork couldn't be kept in the gallery.")) }
        do {
            try session.save(dir: dir)
        } catch {
            return .failed(tr("This artwork couldn't be kept in the gallery."), reason: ImportProblem.reason(error))
        }
        guard let saved = reservation.reviewPublished() else { return .failed(tr("This artwork couldn't be kept in the gallery.")) }
        // its time-lapse: the settings, and its videos as they are
        let segments = FileManager.default.temporaryDirectory.appendingPathComponent("segments-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: segments) }
        if let lapse = try? packageTimeLapse(path: copy.path, dir: segments.path) {
            guard Gallery.store.mobileOpenCurrent(review: saved) else { return .failed(tr("This artwork couldn't be kept in the gallery.")) }
            ArtworkTimeLapse(dir: dir).take(lapse)
        }
        // its own preview, as the gallery's thumbnail until it is opened
        guard Gallery.store.mobileOpenCurrent(review: saved) else { return .failed(tr("This artwork couldn't be kept in the gallery.")) }
        _ = keepPackageThumbnail(path: copy.path, dir: dir)
        guard let review = reservation.publication() else {
            return .failed(tr("This artwork couldn't be kept in the gallery."))
        }
        return .made(review)
    }

    /// A PDF made into a new artwork named after its file: each page a layer, drawn on white at
    /// `pdfDpi` (the long side kept within `pdfMostSide`) and fitted to the first page's size.
    private func bringPdf(_ copy: URL, title: String, destination: GalleryCreationDestination?) -> Imported {
        guard let document = PDFDocument(url: copy), document.pageCount > 0, let first = document.page(at: 0) else {
            return .failed(tr("This PDF can't be opened."))
        }
        func size(_ page: PDFPage) -> CGSize {
            let box = page.bounds(for: .cropBox).size
            return page.rotation % 180 == 0 ? box : CGSize(width: box.height, height: box.width)
        }
        let start = size(first)
        let scale = min(CGFloat(pdfDpi) / 72, pdfMostSide / max(start.width, start.height, 1))
        let w = max((start.width * scale).rounded(), 1)
        let h = max((start.height * scale).rounded(), 1)
        // more pages than a canvas this size holds as layers: none drawn, as none will be taken
        let most = layersFor(width: UInt32(w), height: UInt32(h))
        guard UInt32(document.pageCount) <= most else {
            return .failed(tr("This PDF has more pages than a canvas its size can hold as layers ({0}).", most))
        }
        let pages = FileManager.default.temporaryDirectory.appendingPathComponent("pdf-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: pages, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: pages) }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: w, height: h), format: format)
        for i in 0 ..< document.pageCount {
            guard let page = document.page(at: i) else { continue }
            let box = size(page)
            // each page fitted into the canvas, in its middle
            let fit = min(w / box.width, h / box.height)
            let data = renderer.pngData { drawing in
                UIColor.white.setFill()
                drawing.fill(CGRect(x: 0, y: 0, width: w, height: h))
                let context = drawing.cgContext
                context.translateBy(x: (w - box.width * fit) / 2, y: (h + box.height * fit) / 2)
                context.scaleBy(x: fit, y: -fit)
                page.draw(with: .cropBox, to: context)
            }
            try? data.write(to: pages.appendingPathComponent("page-\(i + 1).png"))
        }
        guard !cancelled, let reservation = GalleryImportReservation(destination: destination) else {
            return .failed(tr("This PDF can't be opened."))
        }
        defer { reservation.finish() }
        guard let dir = reservation.path() else { return .failed(tr("This PDF can't be opened.")) }
        let outcome = importPages(
            pages: pages.path, count: UInt32(document.pageCount), width: UInt32(w), height: UInt32(h),
            dpi: pdfDpi, dir: dir, name: title
        )
        switch outcome {
        case .imported:
            guard let review = reservation.publication() else { return .failed(tr("This PDF can't be opened.")) }
            return .made(review)
        case let .tooManyPages(most):
            return .failed(tr("This PDF has more pages than a canvas its size can hold as layers ({0}).", most))
        case .unreadable:
            return .failed(tr("This PDF can't be opened."))
        }
    }

    // MARK: sharing

    /// The export card's Cancel: the card goes at once, the artwork being written stops, and nothing
    /// is shared.
    func cancelExport() {
        cancelled = true
        shareRuns += 1
        openToExport.cancel()
        AppLog.info("Menrva", "a share from the gallery was cancelled: its card went at once")
        exportShown = nil
    }

    /// Each share from the gallery's number: one cancelled (or begun after it) stops.
    @ObservationIgnored private var shareRuns = 0
    /// The artwork being written for a share, so Cancel reaches it.
    @ObservationIgnored private let openToExport = OpenToExport()

    /// The artwork being written for a share from the gallery, opened just for it, so the card's
    /// Cancel reaches it (it stopped only between artworks).
    final class OpenToExport: @unchecked Sendable {
        private let lock = NSLock()
        private var session: CanvasSession?
        private var stopped = false

        /// The artwork being written now (nil: closed); one opened after a Cancel stops at once.
        func opened(_ s: CanvasSession?) {
            lock.lock()
            defer { lock.unlock() }
            session = s
            if let s {
                // (made ready first: a Cancel from here stops it as it begins)
                s.resetExportProgress()
                if stopped {
                    s.cancelExport()
                }
            }
        }

        func cancel() {
            lock.lock()
            defer { lock.unlock() }
            stopped = true
            session?.cancelExport()
        }

        /// A new share begins: Cancel is for it from here.
        func begin() {
            lock.lock()
            defer { lock.unlock() }
            stopped = false
        }
    }

    private static func fileExtension(_ format: String) -> String {
        switch format {
        case "PSD": ".psd"
        case "PDF": ".pdf"
        case "JPEG": ".jpg"
        case "PNG": ".png"
        case "TIFF": ".tif"
        case "Procreate": ".procreate"
        default: ".procraft"
        }
    }

    private static func write(
        _ a: GalleryArtwork, format: String, to url: URL, quality: UInt8, open: OpenToExport = OpenToExport()
    ) -> Bool {
        let began = Date()
        let session: CanvasSession
        do {
            // (a model's artwork whole, as sharing it open does: a package would leave the model out)
            if format == nativePackageFormat, try shareModelArtwork(dir: a.dir, path: url.path) {
                return true
            }
            session = try CanvasSession.open(dir: a.dir)
        } catch {
            AppLog.warn("Menrva", "an artwork couldn't be opened to be written as \(format): \(error)")
            return false
        }
        open.opened(session)
        defer { open.opened(nil) }
        guard session.prepareOffscreen() else {
            AppLog.warn("Menrva", "an artwork's canvas couldn't be made to write it as \(format) (the line before says why)")
            return false
        }
        do {
            switch format {
            case "PDF": try session.exportPdf(path: url.path, layers: false, quality: quality)
            case "PSD": try session.exportPsd(path: url.path)
            case "TIFF": try session.exportTiff(path: url.path)
            case "PNG": try session.exportPng(path: url.path)
            case "JPEG": try session.exportJpeg(path: url.path)
            default: try session.exportPackage(path: url.path, seed: UInt64.random(in: 0 ... UInt64.max), timeLapse: ArtworkTimeLapse(dir: a.dir).forPackage())
            }
            AppLog.info("Menrva", "an artwork written as \(format) from the gallery in \(Int(Date().timeIntervalSince(began) * 1000)) ms")
            return true
        } catch {
            AppLog.warn("Menrva", "an artwork couldn't be written as \(format): \(error)")
            return false
        }
    }

    /// A separate temporary folder for each request, retaining the real file's name and extension.
    /// A drag may offer both modern and legacy type identifiers; one consumer's file must not be
    /// overwritten by a second materialization while the first consumer still reads it.
    static func dragDestination(named name: String, in exports: URL) throws -> URL {
        let folder = exports.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        return folder.appendingPathComponent(name)
    }

    /// A separate exclusively created folder for each group PDF, keeping its
    /// user-visible name. In particular, repeated Study.pdf shares must not
    /// point to or overwrite the same URL.
    static func groupPdfDestination(named name: String, in exports: URL, nextID: () -> UUID = UUID.init) throws -> URL {
        for _ in 0 ..< 32 {
            let folder = exports.appendingPathComponent("group-pdf-" + nextID().uuidString, isDirectory: true)
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
                return folder.appendingPathComponent(name)
            } catch let error as CocoaError where error.code == .fileWriteFileExists {
                continue
            }
        }
        throw CocoaError(.fileWriteFileExists)
    }

    /// A completed group book is owned by its actual regular-file identity,
    /// not merely its URL. A cancel after that file changed must not unlink it.
    struct GroupPdfOwned: Sendable {
        private struct Stamp: Equatable, Sendable {
            let device: UInt64
            let inode: UInt64
            let size: UInt64
            let modified: Date
        }

        let url: URL
        private let expected: Stamp

        private static func stamp(_ url: URL) -> Stamp? {
            guard let a = try? FileManager.default.attributesOfItem(atPath: url.path),
                  a[.type] as? FileAttributeType == .typeRegular,
                  let dev = a[.systemNumber] as? NSNumber,
                  let ino = a[.systemFileNumber] as? NSNumber, ino.uint64Value != 0,
                  let size = a[.size] as? NSNumber,
                  let modified = a[.modificationDate] as? Date else { return nil }
            return Stamp(device: dev.uint64Value, inode: ino.uint64Value, size: size.uint64Value, modified: modified)
        }

        init?(_ url: URL) {
            guard let stamp = Self.stamp(url) else { return nil }
            self.url = url
            self.expected = stamp
        }

        func stillOwned() -> Bool { Self.stamp(url) == expected }

        func abandon() {
            if stillOwned(), url.path.withCString({ Darwin.unlink($0) }) == 0 {
                url.deletingLastPathComponent().path.withCString { _ = Darwin.rmdir($0) }
            }
        }
    }

    /// Only an empty directory can be removed from a failed group reservation.
    private static func removeEmptyGroupDirectory(_ folder: URL) {
        _ = folder.path.withCString { Darwin.rmdir($0) }
    }

    /// The artwork as a file for a drag out of the gallery, made when the other app asks for it.
    func fileForDrag(_ a: GalleryArtwork, format: String, done: @escaping (URL?) -> Void) {
        let name = exportFileName(name: a.name, package: false) + Self.fileExtension(format)
        work.async {
            guard let url = try? Self.dragDestination(named: name, in: Sharing.exportsDir) else {
                done(nil)
                return
            }
            let written = onBigStack { Self.write(a, format: format, to: url, quality: PdfQuality.best) }
            if !written {
                try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
            }
            done(written ? url : nil)
        }
    }

    /// `list` as one PDF at `url`, a page each in their order (each its picture at its own size,
    /// kept at `quality`); one that can't be read is left out. False if cancelled or none could be
    /// written. Slow: off the main thread.
    private func book(_ list: [GalleryArtwork], to url: URL, quality: UInt8, run: Int) -> Bool {
        guard let book = try? PdfBook.create(path: url.path, quality: max(quality, 1)) else { return false }
        for (i, a) in list.enumerated() {
            // left unfinished, the book leaves nothing
            if cancelled || run != shareRuns {
                return false
            }
            if let session = try? CanvasSession.open(dir: a.dir) {
                openToExport.opened(session)
                do {
                    guard session.prepareOffscreen() else { throw CocoaError(.fileReadUnknown) }
                    try book.add(session: session)
                } catch {
                    AppLog.warn("Menrva", "page \(i + 1) of \(list.count) of a PDF left out: \(error)")
                }
                openToExport.opened(nil)
            }
            let progress = Float(i + 1) / Float(list.count)
            DispatchQueue.main.async { [weak self] in self?.exportShown = ProgressShown(progress: progress) }
        }
        return book.pages() > 0 && (try? book.finish()) != nil
    }

    /// `list` written as `format` for the share sheet, hanging from `from`; several as a PDF are one
    /// file named `group`, a page each.
    func share(
        _ list: [GalleryArtwork], format: String, quality: UInt8 = PdfQuality.best, group: String = GalleryModel.groupName,
        from: CGRect?
    ) {
        guard exportShown == nil, importShown == nil else { return }
        cancelled = false
        shareRuns += 1
        let run = shareRuns
        let open = openToExport
        open.begin()
        exportShown = ProgressShown(progress: 0)
        let dir = Sharing.exportsDir
        let suffix = Self.fileExtension(format)
        work.async { [weak self] in
            var used = Set<String>()
            var files: [URL] = []
            var missed = 0
            if format == "PDF", list.count >= 2 {
                let name = exportFileName(name: group, package: false) + suffix
                var receipt: GroupPdfOwned?
                if let url = try? Self.groupPdfDestination(named: name, in: dir) {
                    if onBigStack({ self?.book(list, to: url, quality: quality, run: run) }) == true,
                       let owned = GroupPdfOwned(url) {
                        files.append(url)
                        receipt = owned
                    } else {
                        Self.removeEmptyGroupDirectory(url.deletingLastPathComponent())
                    }
                }
                let groupOwner = receipt
                DispatchQueue.main.async {
                    self?.exported(files, from: from, run: run, missed: 0, of: list.count, groupedPdf: groupOwner)
                }
                return
            }
            for (i, a) in list.enumerated() {
                guard let self, !self.cancelled, run == self.shareRuns else { break }
                let base = exportFileName(name: a.name, package: false)
                var name = base
                var n = 2
                while !used.insert(name).inserted {
                    name = "\(base) \(n)"
                    n += 1
                }
                let url = dir.appendingPathComponent(name + suffix)
                if onBigStack({ Self.write(a, format: format, to: url, quality: quality, open: open) }) {
                    files.append(url)
                } else if !self.cancelled {
                    missed += 1
                }
                let progress = Float(i + 1) / Float(max(list.count, 1))
                DispatchQueue.main.async {
                    guard run == self.shareRuns, !self.cancelled else { return }
                    self.exportShown = ProgressShown(progress: progress)
                }
            }
            DispatchQueue.main.async { self?.exported(files, from: from, run: run, missed: missed, of: list.count) }
        }
    }

    private func exported(_ files: [URL], from: CGRect?, run: Int, missed: Int, of count: Int, groupedPdf: GroupPdfOwned? = nil) {
        if cancelled || run != shareRuns {
            // (the card went with the Cancel; what it made goes too)
            if let groupedPdf {
                groupedPdf.abandon()
            } else {
                for file in files {
                    try? FileManager.default.removeItem(at: file)
                }
            }
            if run == shareRuns {
                exportShown = nil
            }
            return
        }
        guard !files.isEmpty else {
            exportShown = nil
            message = tr("The artwork couldn't be exported.")
            return
        }
        // some written, some not: those left out said, not shared as if all were
        if missed > 0 {
            message = missed == 1
                ? tr("1 of {0} artworks couldn't be exported and was left out.", count)
                : tr("{0} of {1} artworks couldn't be exported and were left out.", missed, count)
        }
        exportShown = ProgressShown(progress: 1, done: true)
        DispatchQueue.main.asyncAfter(deadline: .now() + doneShown) { [weak self] in
            if let groupedPdf {
                guard let self, run == self.shareRuns, !self.cancelled, groupedPdf.stillOwned() else {
                    groupedPdf.abandon()
                    if let self, run == self.shareRuns { self.exportShown = nil }
                    return
                }
            }
            self?.exportShown = nil
            Sharing.share(files, from: from)
        }
    }
}
