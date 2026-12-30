#!/usr/bin/env python3
"""Verify fresh, named local Android JUnit receipts; never infer success from Gradle's exit alone."""
import argparse
from dataclasses import dataclass
import hashlib
from pathlib import Path
import stat
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parent.parent
MAX_XML = 8 * 1024 * 1024
MINI = "hex.vncvltvred.menrva.mini."
UI = "hex.vncvltvred.menrva.ui."
CANVAS = "hex.vncvltvred.menrva.canvas."


@dataclass(frozen=True)
class Required:
    methods: tuple[str, ...]
    sdk: int | None = None


# The library contains its own local tests, not the app's copy of Mini production sources.
MINI_UI = {
    MINI + "MiniTaperPartOwnerTest": Required((
        "linkedPrimaryDragCannotWriteUnlinkedSecondaryOrResurrectOnReturningPrimary",
        "linkedWritesKeepTheirOrderAndReportOnlyEffectiveChange",
    )),
    MINI + "MiniPressureCurveOwnerTest": Required((
        "staleContactCannotReadOrWriteAnotherPartOrReturnToItsOriginalPart",
        "curveChangeWhileReadingCannotAdmitTheOldContact",
    )),
    MINI + "MiniGuideSliderContactsTest": Required((
        "oldContactCannotWriteOrFinishAfterChangingKindAndReturning",
        "delayedDisposalOfAReplacedViewCannotEndTheNewViewsContact",
        "onlyLastCurrentSliderEndsTheGroupAndGridSizeRequiresAGrid",
    )),
    MINI + "MiniStudioVisitTest": Required((
        "recreatingTheViewLeavesItsDraftAndNewBrushInTheSameVisitUntilDone",
        "normalPanelCloseKeepsNameButCancelAndTeardownCannotApproveOne",
        "staleVisitOrForeignSessionCannotCloseTheActiveOne",
    )),
    MINI + "MiniSignatureCustodyTest": Required((
        "miniLibraryRetainsUntouchedSignatureAndExplicitClearIntent",
    )),
    MINI + "MiniCanvasInfoTextDraftTest": Required((
        "miniUsesIndependentTextEditsAndRetainsUnchangedImportedAuthor",
    )),
    MINI + "MiniCanvasInfoDiskTest": Required((
        "statisticsStartsOnlyOnItsOwnPageAndRetiresTheEarlierAppearance",
    )),
    MINI + "MiniCanvasTabTest": Required((
        "thePagesReadAsThePhoneShowsThem",
        "everyRailCellFitsInsideTheScrollableContentAtFractionalDensities",
    )),
    MINI + "MiniActionsAddTest": Required((
        "eachCameraRequestUsesItsOwnFileOutsideTheShareFolder",
    )),
}

# Both app variants compile the Mini interface and the shared canvas/editor sources.
# Robolectric may append its configured SDK marker, or preserve the plain method name.
APP = {
    MINI + "MiniTaperPartGestureTest": Required((
        "heldTaperDragIsCancelledByPartSwitchAndCannotResumeAfterReturning",
    ), sdk=35),
    MINI + "MiniPressureCurveGestureTest": Required((
        "heldCurveDragDoesNotWriteAnotherPartOrResumeAfterReturning",
        "staleOrConsumedReleaseIsNotATapDeleteButFreshContactRemainsLegal",
    ), sdk=35),
    MINI + "MiniGuideSliderGestureTest": Required((
        "heldSliderCannotEditAnotherGuideKindOrReviveAfterReturning",
        "removingTheSliderEndsItsCurrentGroupOnceWithoutHandingOffTheContact",
    ), sdk=35),
    MINI + "MiniStudioUnitParityTest": Required((
        "miniSizeScatterAndPreviewScaleMatchFullAcrossNormalizedTravel",
    )),
    UI + "CanvasSignatureDraftTest": Required((
        "anEmptyOrUnavailableReadDoesNotBecomeAClearUntilAsked",
        "staleSessionFolderOrReopenedVisitCannotApproveTheOldDraft",
    )),
    UI + "CanvasSignatureGestureTest": Required((
        "explicitClearWhileHeldCannotBeUndoneByThatOldFinger",
    ), sdk=35),
    CANVAS + "MaterialThumbnailOwnerTest": Required((
        "oldMaterialTileCannotPublishOnAnotherPartOrReturnToTheSamePart",
        "newestReadWinsAndClosedOrRecoveredTrayCannotAcceptTheOldRead",
    )),
    CANVAS + "ActiveModelThumbnailOwnerTest": Required((
        "partAndChannelVisitsDoNotReviveAnOldLayerRead",
        "delayedBatchCannotDisplaceNewerLayerReadAndRemovedRowCannotPublish",
    )),
    UI + "LightingSettingsPlacementTest": Required((
        "extremeLogicalBoundsAndArrowNeverExceedTheAvailableFrame",
    )),
    UI + "LightingSettingsReachTest": Required((
        "actualExtremelyShortAndNarrowSettingsScrollsItsTitleAndEachFullAction",
        "ordinaryConstrainedSettingsKeepsItsHeadingAndNativeActionBehavior",
    ), sdk=35),
    UI + "PhoneSurfacesReachTest": Required((
        "aLightsSettingsOpenWhereThereIsMoreRoom",
    ), sdk=35),
    UI + "CanvasInfoTextDraftTest": Required((
        "supplementaryCombiningAndJoinedTextReachesTheScalarBudgetIntact",
        "untouchedLongLegacyTextAndExactCombiningRepresentationRemainSeparateFromClear",
    )),
    UI + "CanvasInfoDiskTest": Required((
        "countsNestedOwnedFilesOnlyAndRefusesIncompleteOrCancelledWalk",
        "changedRootAndOldStatisticsAppearanceCannotPublish",
    )),
    UI + "CameraCaptureOwnershipTest": Required((
        "cancelKeepsOrdinaryExportsAndLateResultCannotClaimNewRequest",
        "staleReplacedDirectoryAndLaunchedAbandonDoNotDeleteAnotherFile",
    )),
    UI + "CameraCaptureRegistryTest": Required((
        "actualTakePictureRegistryRoutesRecreatedAndDuplicateResultsByExactRequestKey",
        "actualFullAndMiniProvidersExposeDedicatedCapturePathOnlyByItsNewAlias",
    ), sdk=35),
    MINI + "MiniCanvasInfoReachTest": Required((
        "shortWindowCanScrollEveryTabAndThePageIndependently",
        "selectedTabRemainsReachableAsKeyboardInsetsShrinkAndReturn",
    ), sdk=35),
    # Preserve all previously affected compilation classes and the newly
    # reported runtime failures in both real app variants.
    CANVAS + "UprightTest": Required((
        "a photo's turn is read from its file, none where it says none",
        "each of the eight ways turns the pixels as EXIF says",
    ), sdk=36),
    "hex.vncvltvred.menrva.gallery.DragExportFileTest": Required((
        "retainedDescriptorReadsItsOwnBytesAndReplacementLeafIsNotOpenedOrDeleted",
    ), sdk=35),
    MINI + "MiniKeptTest": Required((
        "whatChangesTheLibraryKeepsIt",
    ), sdk=35),
    UI + "TextHandleTouchTest": Required((
        "aFingerOnAHandleDragsItAndTheTextStays",
        "aHandleIsNoSmallerForAFingerInASmallerInterface",
        "draggingOutsideMovesTheViewWithoutEndingText",
        "pinchingOutsideZoomsAndStationaryMultiFingerTapsStillUndoAndRedo",
        "secondFingerBeforeManipulationNavigatesEvenOverTheTextOrHandle",
        "secondFingerAfterSideManipulationFinishesSideWithoutRetargeting",
        "elsewhereTheTextMovesItsSideIsDraggedAndATapOutsideEndsIt",
    ), sdk=35),
    UI + "GalleryMoreMenuOwnerTest": Required((
        "resizedHeaderWithoutMoreCannotLeaveAnInvisibleInterceptorOrReopenOnReturn",
        "anotherStackOrForegroundVisitRetiresOldMenuAndCurrentDismissDoesNotPassItsTapThrough",
        "aHeldRowRetiredByNavigationCannotDispatchUponItsLateUp",
        "ordinaryCloseFadeHasNoTouchableRowsOrBodyAndOldCallbacksCannotConsumeNewRequest",
        "nativeHeaderAndGalleryRoutesUseOneExactOverflowOwner",
    ), sdk=35),
    UI + "GallerySelectionOwnerTest": Required((
        "equalLookingReplacementCannotInheritTheOriginalPickOrLateRowTap",
        "aNewStackMemberCannotBeAddedToAnOldMultiselectionOrConfirmation",
        "sameListingRetainsOrderButOldSelectionAndVisitCannotExecuteAfterExplicitChanges",
        "controlledComposeListingReplacementRequiresFreshVisiblePickBeforeAction",
        "actualFullGalleryPublicationAndAllSelectedActionRoutesUseTheSameExactOwner",
    ), sdk=35),
    UI + "StationaryBatchDeliveryTest": Required((
        "injectedBatchesKeepTimesAndLocalCoordinatesOnBothPasses",
        "offsetBatchKeepsPointerIdsAndHistoriesInAscendingIdOrder",
    ), sdk=35),
    UI + "DiscSnapTest": Required((
        "firstTapMustBeShortStationaryAndActuallyLifted",
        "gapDistanceAndPlatformMinimumAllMatter",
        "secondTouchUnlocksOnlyWhenItBecomesADragAndCannotArmAnotherSnap",
        "deliberateDoubleTapSnapsButPenDropoutsAndContinuedDragFollowThePointer",
        "coalescedOutAndBackMotionIsNotATapAndReleasesAnAlreadySnappedDrag",
        "consumedUpAndPinchRemainDisarmedBeforeANewTouch",
        "bothColourDiscOwnersUseTheSameActualSnapAndDragPath",
    ), sdk=35),
    UI + "LibraryCardPinchTest": Required((
        "insertedDuplicateDoesNotTakeThePinchedCardsOriginalPosition",
        "disappearedCardOrRetiredVisitCannotOpenTheNewOccupant",
        "emptyStartAndCanceledPinchCannotAcquireAnotherCard",
        "thresholdIsStrictAndCurrentIdentityRemainsRequired",
        "actualGridAndViewModelUseStableCardAndVisitRatherThanNumericalSlot",
    ), sdk=35),
    UI + "ReferencePictureGestureTest": Required((
        "bothEditionRoutesFitOnlyOnTheSecondGenuineReleaseNotCancelOrConsumedUp",
        "bothEditionRoutesKeepSingleTapAndAllowSecondDragOrPinchInsteadOfFit",
        "completedCandidateRequiresPlatformGapNearbyContactAndSamePointerKind",
        "actualFullAndMiniReferenceOwnersDispatchTheSharedRecognizer",
    ), sdk=35),
    UI + "GalleryThumbnailOwnerTest": Required((
        "actualOpenedPngRejectsEqualMtimeReplacementAndMalformedLatestSource",
    ), sdk=35),
    UI + "Issue659CatalogRoutingTest": Required((
        "actualLabelsFollowCatalogOnSecondLanguageWithoutChangingEnumsOrSources",
        "translatedSwipeShareStillCapturesItsActualWindowAnchorAndEachDistinctAction",
    ), sdk=35),
    UI + "LightingStudioDragTouchTest": Required((
        "actualGestureRetainsFineBatchedAndReleaseOnlyDisplacement",
    ), sdk=35),
    UI + "PaletteRenameTest": Required((
        "bothViewsShareTheHeaderAndTranslateCompactAndCards",
    ), sdk=35),
}

TASKS = {
    ":app:testFullDebugUnitTest": ("android/app/build/test-results/testFullDebugUnitTest", APP),
    ":app:testMiniDebugUnitTest": ("android/app/build/test-results/testMiniDebugUnitTest", APP),
    ":mini-ui:testDebugUnitTest": ("mini/android/ui/build/test-results/testDebugUnitTest", MINI_UI),
}


# Public Full and Mini runners cover disjoint task roots. Private dispatch
# retains the complete original inventory.
LANES = {
    "full": (":app:testFullDebugUnitTest",),
    "mini": (":app:testMiniDebugUnitTest", ":mini-ui:testDebugUnitTest"),
    "all": tuple(TASKS),
}


class ReceiptError(ValueError):
    pass


@dataclass(frozen=True)
class Report:
    data: bytes
    modified_ns: int
    regular: bool = True


def read_report(path, *, peers=()):
    before = path.lstat()
    if not stat.S_ISREG(before.st_mode):
        return Report(b"", before.st_mtime_ns, regular=False)
    # Full and Mini share class names. The same physical XML cannot attest both.
    for peer in peers:
        try:
            other = peer.lstat()
        except FileNotFoundError:
            continue
        if (before.st_dev, before.st_ino) == (other.st_dev, other.st_ino):
            raise ReceiptError(f"XML receipt shared with another task: {peer}")
    if before.st_size > MAX_XML:
        raise ReceiptError(f"XML receipt too large: {path}")
    with path.open("rb") as file:
        data = file.read(MAX_XML + 1)
    after = path.lstat()
    def identity(info):
        return (info.st_dev, info.st_ino, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns)

    if identity(before) != identity(after) or len(data) != before.st_size:
        raise ReceiptError(f"XML receipt changed while reading: {path}")
    return Report(data, before.st_mtime_ns)


def check_suite(report, class_name, required, not_before_ns):
    if not report.regular or report.modified_ns < not_before_ns:
        raise ReceiptError("missing, non-regular or stale report")
    if not report.data or len(report.data) > MAX_XML or b"<!DOCTYPE" in report.data:
        raise ReceiptError("empty, oversized or unsupported XML")
    try:
        suite = ET.fromstring(report.data)
    except ET.ParseError as error:
        raise ReceiptError(f"malformed XML: {error}") from error
    if suite.tag != "testsuite" or suite.get("name") != class_name:
        raise ReceiptError("XML suite is not the required test class")
    cases = suite.findall("testcase")
    try:
        counts = {key: int(suite.get(key, "")) for key in ("tests", "skipped", "failures", "errors")}
    except ValueError as error:
        raise ReceiptError("missing or invalid suite counters") from error
    if counts != {"tests": len(cases), "skipped": 0, "failures": 0, "errors": 0}:
        raise ReceiptError(f"unexecuted or failed cases: {counts}")
    names = set()
    for case in cases:
        name = case.get("name")
        if not name or case.get("classname") != class_name or name in names:
            raise ReceiptError("wrong, unnamed or duplicate testcase")
        if any(case.find(tag) is not None for tag in ("skipped", "failure", "error")):
            raise ReceiptError(f"testcase is not a pass: {name}")
        names.add(name)
    passed = []
    for method in required.methods:
        choices = {method}
        if required.sdk is not None:
            choices.add(f"{method}[{required.sdk}]")
        found = names & choices
        if len(found) != 1:
            raise ReceiptError(f"required test not uniquely executed: {method}")
        passed.append(found.pop())
    return passed


def verify(root, not_before_ns, loader=None, *, lane="all"):
    results = []
    for task in LANES[lane]:
        directory, classes = TASKS[task]
        for class_name, required in classes.items():
            path = root / directory / f"TEST-{class_name}.xml"
            try:
                if loader is None:
                    peers = (root / other_dir / path.name
                             for other, (other_dir, suites) in TASKS.items()
                             if other != task and class_name in suites)
                    report = read_report(path, peers=peers)
                else:
                    report = loader(path)
                passed = check_suite(report, class_name, required, not_before_ns)
            except (ReceiptError, OSError) as error:
                raise ReceiptError(f"{task}: {path}: {error}") from error
            results.append((task, class_name, passed, hashlib.sha256(report.data).hexdigest()))
    return results


def self_test():
    # Synthetic XML, exclusively to test the verifier. Never report this as Android execution.
    started = 100
    root = Path("/fixture")

    def xml(class_name, methods, *, counters=None, child=None, wrong_class=None):
        suite = ET.Element("testsuite", name=class_name, tests=str(len(methods)), skipped="0", failures="0", errors="0")
        if counters:
            suite.attrib.update(counters)
        for i, method in enumerate(methods):
            case = ET.SubElement(suite, "testcase", classname=wrong_class or class_name, name=method)
            if child and i == 0:
                ET.SubElement(case, child)
        return ET.tostring(suite)

    reports = {}
    for _, (directory, classes) in TASKS.items():
        for class_name, required in classes.items():
            names = [f"{m}[{required.sdk}]" if required.sdk else m for m in required.methods]
            path = root / directory / f"TEST-{class_name}.xml"
            reports[path] = Report(xml(class_name, names), started + 1)
    want = sum(len(spec.methods) for _, (_, classes) in TASKS.items() for spec in classes.values())
    assert sum(len(passed) for _, _, passed, _ in verify(root, started, reports.__getitem__)) == want

    full = verify(root, started, reports.__getitem__, lane="full")
    mini = verify(root, started, reports.__getitem__, lane="mini")
    assert full + mini == verify(root, started, reports.__getitem__)
    # Independent files with identical XML are valid. A hard link is one receipt.
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        for path, report in reports.items():
            output = base / path.relative_to(root)
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(report.data)
        assert verify(base, started) == full + mini
        name = f"TEST-{next(iter(APP))}.xml"
        original = base / TASKS[":app:testFullDebugUnitTest"][0] / name
        copy = base / TASKS[":app:testMiniDebugUnitTest"][0] / name
        copy.unlink()
        copy.hardlink_to(original)
        for lane in ("full", "mini", "all"):
            try:
                verify(base, started, lane=lane)
            except ReceiptError as error:
                if "shared with another task" not in str(error):
                    raise
            else:
                raise AssertionError(f"{lane} accepted a shared XML receipt")

    for lane, expected in (("full", full), ("mini", mini)):
        directories = {root / TASKS[task][0] for task in LANES[lane]}
        own = {path: report for path, report in reports.items() if path.parent in directories}
        assert verify(root, started, own.__getitem__, lane=lane) == expected
        for path in own:
            missing = dict(own)
            del missing[path]
            def load(path):
                if path not in missing:
                    raise FileNotFoundError(path)
                return missing[path]
            try:
                verify(root, started, load, lane=lane)
            except ReceiptError:
                pass
            else:
                raise AssertionError("lane accepted a missing required class")

    def refuse_inventory(invalid):
        def load(wanted):
            if wanted not in invalid:
                raise FileNotFoundError(wanted)
            return invalid[wanted]

        try:
            verify(root, started, load)
        except ReceiptError:
            return
        raise AssertionError("invalid receipt inventory accepted")

    def refuse(path, changed):
        invalid = dict(reports)
        if changed is None:
            del invalid[path]
        else:
            invalid[path] = changed
        refuse_inventory(invalid)

    # Every named method must execute in its own task root, not merely
    # appear in the class or in a successful report from the other variant.
    # Exercise the complete current manifest rather than one older class.
    for task, (directory, classes) in TASKS.items():
        other_directory = next(path for name, (path, _) in TASKS.items() if name != task)
        for class_name, required in classes.items():
            path = root / directory / f"TEST-{class_name}.xml"
            names = [f"{m}[{required.sdk}]" if required.sdk else m for m in required.methods]
            for name in names:
                others = [method for method in names if method != name]
                refuse(path, Report(xml(class_name, others), started + 1))
                refuse(path, Report(xml(class_name, [name] + others, child="skipped"), started + 1))
            invalid = dict(reports)
            invalid[root / other_directory / path.name] = invalid.pop(path)
            refuse_inventory(invalid)

    path = root / TASKS[":mini-ui:testDebugUnitTest"][0] / f"TEST-{MINI}MiniPressureCurveOwnerTest.xml"
    cls = MINI + "MiniPressureCurveOwnerTest"
    methods = list(MINI_UI[cls].methods)
    good = reports[path]
    for bad in (
        None, Report(good.data, started - 1), Report(good.data, started + 1, False),
        Report(b"<broken>", started + 1), Report(b"<!DOCTYPE test><testsuite/>", started + 1),
        Report(xml(cls, methods[:1]), started + 1),
        Report(xml(cls, methods + [methods[0]]), started + 1),
        Report(xml(cls, [], counters={"tests": "2"}), started + 1),
        Report(xml(cls, methods, counters={"skipped": "1"}), started + 1),
        Report(xml(cls, methods, counters={"errors": "1"}), started + 1),
        Report(xml(cls, methods, child="skipped"), started + 1),
        Report(xml(cls, methods, child="failure"), started + 1),
        Report(xml(cls, methods, wrong_class="other.Class"), started + 1),
        Report(xml("other.Class", methods), started + 1),
    ):
        refuse(path, bad)
    # A Full/Mini receipt cannot stand in for the standalone library, and the wrong SDK
    # suffix cannot stand in for the explicitly configured gesture recognizer.
    cls = MINI + "MiniPressureCurveGestureTest"
    path = root / TASKS[":app:testMiniDebugUnitTest"][0] / f"TEST-{cls}.xml"
    methods = list(APP[cls].methods)
    refuse(path, Report(xml(cls, [f"{m}[34]" for m in methods]), started + 1))
    refuse(path, Report(xml(cls, methods + [f"{methods[0]}[35]"]), started + 1))
    assert check_suite(Report(xml(cls, methods), started + 1), cls, APP[cls], started) == methods
    # The shared stationary batch observer must execute in BOTH app variants,
    # with its two unique SDK-35 methods and fresh independent XML.
    cls = UI + "StationaryBatchDeliveryTest"
    methods = APP[cls].methods
    for task in (":app:testFullDebugUnitTest", ":app:testMiniDebugUnitTest"):
        path = root / TASKS[task][0] / f"TEST-{cls}.xml"
        good = reports[path]
        refuse(path, Report(good.data, started - 1))
        refuse(path, Report(xml(cls, [f"{m}[34]" for m in methods]), started + 1))
        refuse(path, Report(xml(cls, [*methods, f"{methods[0]}[35]"]), started + 1))
        assert check_suite(Report(xml(cls, methods), started + 1), cls, APP[cls], started) == list(methods)
    print(f"Unit receipt verifier synthetic fixtures passed ({want} required cases across three task roots).")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--not-before-ns", type=int)
    mode.add_argument("--self-test", action="store_true")
    parser.add_argument("--lane", choices=LANES, default="all")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if args.not_before_ns <= 0:
        parser.error("positive CI start timestamp required")
    try:
        results = verify(ROOT, args.not_before_ns, lane=args.lane)
    except ReceiptError as error:
        print(f"Android unit receipts refused: {error}", file=sys.stderr)
        raise SystemExit(1)
    for task, name, passed, digest in results:
        print(f"{task} {name}: {', '.join(passed)} (XML SHA-256 {digest})")
    print(f"All {sum(len(passed) for _, _, passed, _ in results)} required named local tests passed in fresh XML.")


if __name__ == "__main__":
    main()
