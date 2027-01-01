//! The control record: with `BOLTTY_CONTROL_RECORD=<path>` the window appends, one JSON object a line, every
//! control's painted box, hit box and state, the landmarks the design gate measures, and each activation, in the
//! format of `scripts/window-chrome/RECORD.md`. The controls gate and the design gate read it. Without the variable
//! every call here does nothing and allocates nothing, so an idle window still draws no frames.
//!
//! How a control is measured. [`ControlRecord::wrap`] puts the control in a wrapper that has no border of its own and
//! lays a measuring child over it, so the child's bounds are the control's outer bounds as laid out (layout has
//! already snapped them, `gpui` `taffy.rs` `layout_bounds`) and no border is ever added back. The child inserts a
//! hitbox over those bounds (`Window::insert_hitbox`, `window.rs`), which is where `hit` and the hover state come from.
//! Device pixels are logical pixels times the scale, rounded half toward zero edge by edge, as painting rounds them
//! (`Window::snap_bounds`, `window.rs`, with `round_to_device_pixel` in `util.rs`).
//!
//! The rule for the control builders: the control's interactive element (the one that carries its click, hover and
//! press handlers) must be the element [`ControlRecord::wrap`] wraps and must fill the wrapper, with no margin or
//! padding of the wrapper's own, so the measuring child's hitbox covers exactly what takes the clicks. gpui does not
//! let this module read another element's hitbox, so `hit` can only be as true as that: handlers on some other,
//! smaller or larger element would make `hit` a copy of `box` in effect. The gates' pointer probes one device pixel
//! inside and outside each edge are the check that the real control answers where the record says.
// The control builders call into this module; until they do, nothing in the binary uses it.
#![allow(dead_code)]

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs::OpenOptions,
    io::{self, Write},
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, CursorStyle, DispatchPhase, FocusHandle, Hitbox,
    HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Pixels,
    Styled, Window, canvas, deferred, div, point, px, size,
};
use serde_json::{Value, json};

/// A box in whole device pixels: `[x, y, w, h]` from the window's top-left corner.
pub type DeviceBox = [i32; 4];

/// The environment variable that turns the record on.
const RECORD_VARIABLE: &str = "BOLTTY_CONTROL_RECORD";
/// The planted-fault variable, read only by a build with the `control-faults` feature.
#[cfg(feature = "control-faults")]
const FAULT_VARIABLE: &str = "BOLTTY_CONTROL_FAULT";
/// How much larger the `hit-larger` fault makes a hit box, in device pixels on each side.
const HIT_LARGER_DEVICE_PX: i32 = 4;

/// Rounds half toward zero, as `util.rs` `round_half_toward_zero` does for painting.
fn round_half_toward_zero(value: f32) -> f32 {
    (value.abs() - 0.5).ceil().copysign(value)
}

/// Device pixels from logical `[x, y, w, h]` at `scale`: each edge rounded, the size the difference of the edges.
pub fn device_box(logical: [f32; 4], scale: f32) -> DeviceBox {
    let edge = |value: f32| round_half_toward_zero(value * scale) as i32;
    let [x, y, w, h] = logical;
    let (left, top) = (edge(x), edge(y));
    let (right, bottom) = (edge(x + w).max(left), edge(y + h).max(top));
    [left, top, right - left, bottom - top]
}

fn logical_of(bounds: Bounds<Pixels>) -> [f32; 4] {
    [
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    ]
}

/// A rounded surface (a popover, a dialog, a card): its corner at the corner step in use, and its `surface` line in
/// the record.
pub trait RoundedSurface: Styled + ParentElement + Sized {
    /// Rounds the element from Default's radius `base` and records it as surface `name`.
    fn rounded_surface(self, record: &ControlRecord, name: &'static str, base: f32) -> Self {
        let radius = crate::tokens::radius_now(base);
        self.rounded(px(crate::tokens::painted(radius, base)))
            .child(record.surface(name, radius))
    }
}

impl<E: Styled + ParentElement> RoundedSurface for E {}

/// [`device_box`] of bounds measured in a frame.
pub fn device_box_of(bounds: Bounds<Pixels>, scale: f32) -> DeviceBox {
    device_box(logical_of(bounds), scale)
}

/// The variable with which a gate fails the window's workspace lane once, read only by a build with the
/// `control-faults` feature.
#[cfg(feature = "control-faults")]
const LANE_FAIL_VARIABLE: &str = "BOLTTY_LANE_FAIL_ONCE";

/// Whether the first answer on the window's workspace lane is to fail as if the server had refused it
/// (`BOLTTY_LANE_FAIL_ONCE=1`), so a gate can show that the lane outlives a failure. Always false in a build without
/// the `control-faults` feature.
pub(crate) fn lane_fail_once() -> bool {
    #[cfg(feature = "control-faults")]
    {
        std::env::var(LANE_FAIL_VARIABLE).is_ok_and(|value| value == "1")
    }
    #[cfg(not(feature = "control-faults"))]
    {
        false
    }
}

/// The fault the gates plant (`BOLTTY_CONTROL_FAULT`), if any: a build without the `control-faults` feature has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Faults {
    #[default]
    None,
    // Motion (scripts/motion), read with [`Faults::is`].
    MotionClockIgnored,
    SwitchKnobLinear,
    StateWaitsForMotion,
    ReverseFromEnd,
    SegmentPlateSnaps,
    FieldRingSnaps,
    CheckMarkSnaps,
    CaretGlideSnaps,
    CaretBlinkCuts,
    CaretGlideStalls,
    CaretCellDrift,
    MenuScaled,
    MenuOutSlow,
    DialogScrimApart,
    FoldStretches,
    FoldSnaps,
    CardNoSlide,
    PaneReflowsEachFrame,
    HoverRowsSnap,
    MotionWhileOff,
    MotionNeverStops,
    MotionWhileUnfocused,
    CloseFadeKeepsLastFrame,
    // Smooth scrolling (scripts/scroll), read with [`Faults::is`].
    SmoothRowDefaultOff,
    SmoothResetWritesDefault,
    TerminalScrollJumps,
    ScrollSettlesBetweenLines,
    SelectionShiftedAfterGlide,
    OutputGlides,
    TouchpadGlides,
    ListScrollJumps,
    ListStepDiffers,
    PageKeyJumps,
    SmoothOffGlides,
    SmoothIgnoresAnimations,
    ScrollNeverSettles,
    // Accounts & models (scripts/accounts).
    LateStatusOverwrites,
    SigninWithoutKeyring,
    AccountsPageLast,
    AiHelpListsAllModels,
    CardOpenListsModels,
    CardsReordered,
    ChatgptOnEveryCard,
    ConsentDefaultOpen,
    ConsentOpensListener,
    DialogWiderThanWindow,
    EmptyKeySaved,
    KeepRemovesModels,
    KeyFallbackFile,
    KeyFieldPlain,
    KeyInConfig,
    KeyInLog,
    KeyInRecord,
    KeyPerModel,
    KeyShownAfterSave,
    LegacyKeyMigrated,
    OpenTestsKeys,
    PlanNoteMissing,
    PostaiAccountsPage,
    RemoveClearsOtherProvider,
    RemoveFocusOnRemove,
    RemoveKeepsItem,
    RemoteWindowSendsAiOps,
    ResetPageOffered,
    SigninInRemoteWindow,
    // Planted faults of the sign-in and system prompt screens.
    ModelRowsMerged,
    ChipShortName,
    KeyRemovalTakesSignin,
    PreviewOwnComposer,
    PageResetClearsPrompts,
    SignoutAsksNothing,
    SigninRemoteEnabled,
    PasteErrorHidden,
    AgentGetsPrompt,
    SigninCardAliveWithoutKeyring,
    WindowRowMissing,
    WindowSourceWrong,
    FieldOverwritesOnError,
    ShareWrong,
    ShareWithoutCounters,
    NoticeSendsQuestion,
    NoticeNoButton,
    CompactNowDead,
    LineMissing,
    LineTextWrong,
    TokenRowNo401,
    HitLarger,
    PressFires,
    TabSkip,
    BorderTwoPixels,
    PopoverOverOpener,
    EscLosesFocus,
    PaletteNoRun,
    SaveNotWritten,
    MarkerStays,
    SyntaxOffByOne,
    CloseDropsPending,
    HideAsks,
    HideXCloses,
    PaletteHideCloses,
    ShowLosesActive,
    HideDropsDirty,
    ShowLosesPlace,
    OpenStaysHidden,
    ShowButtonAlways,
    GuardSkipsHidden,
    LastTabHides,
    RunningCloses,
    ShadeCoversAll,
    JobsIgnored,
    AnyListedSilences,
    IdleAsks,
    ListByPrefix,
    ListByTitle,
    IdleAgentCloses,
    BlocksAgentIgnored,
    OneQuestionPerPane,
    IdleListed,
    KeyUnasked,
    MenuUnasked,
    PaletteUnasked,
    SideXUnasked,
    TitleXUnasked,
    EnterCloses,
    RepeatCloses,
    SecondPressIgnored,
    EarlyPressCloses,
    KeysPassThrough,
    MousePassesThrough,
    TrustsPromptMarks,
    ClosesWhenFinished,
    ClosesFocusedInstead,
    QuestionOutlivesPane,
    StaleView,
    SilentServerCloses,
    StopHeldByQuestion,
    WindowCloseAsks,
    WindowCloseKills,
    ExitAsks,
    SocketCloseAsks,
    LastPaneKeptRunning,
    ListIgnored,
    AnswerRemembered,
    ButtonsPushedOut,
    DraftIgnored,
    EmptyDraftAsks,
    DraftIgnoresSetting,
    WindowDraftIgnored,
    WindowListsCommands,
    HiddenDraftForgotten,
    FieldKeyboardToPane,
    PaneKeyboardKept,
    KeyboardLeavesSideFilter,
    FilterClearedOnChange,
    KeyboardLeavesSwitcher,
    KeyboardLeavesPalette,
    KeyboardLeavesHistory,
    KeyboardLeavesCompose,
    OpenFileClosedOnChange,
    KeyboardLeavesFindBar,
    KeyboardLeavesHelp,
    KeyboardLeavesEditor,
    KeyboardLeavesSettings,
    FinishedPaneTakesKeyboard,
    HiddenFieldKeepsKeyboard,
    KeyboardLeavesRename,
    RenameSavedOnChange,
    RenameFollowsIndex,
    RenameRowNotDrawn,
    RenameFoldedOpensField,
    /// A pane's question that was answered or ran out leaves the keyboard where it was, on a button that is gone.
    QuestionKeepsKeyboard,
    WmCloseUnguarded,
    TitleXUnguarded,
    SideXUnguarded,
    ClosePaneUnguarded,
    PaletteCloseUnguarded,
    PaneFinishedUnguarded,
    CancelAfterExitNoShell,
    OneQuestionForAll,
    OtherCloseAsks,
    GuardFollowsSetting,
    SavedStillAsks,
    FilesAfterCommand,
    GutterShort,
    EditorFullRelayout,
    EscapesRaw,
    ImeStub,
    BlinkRedrawsAll,
    CommentsOldGrey,
    PreviewNever,
    LimitNotLive,
    CompletionUnfiltered,
    HoverRawMarkdown,
    DiagOffByOne,
    RenameWritesDisk,
    MissingSilent,
    NoticeEveryFile,
    CrashBlocks,
    SlowBlocks,
    FormatWaitsForever,
    DefinitionPeeks,
    ProblemsStale,
    QuickfixRunsLocal,
    SideWidth,
    TabSwitchUnsaved,
    SettingsButtonDead,
    PostAiIgnored,
    StatusLineNotLive,
    FirstKeyToShell,
    ScrollKeysDead,
    CopyModeOffIgnored,
    SessionSettingIgnored,
    CopyKeysReachPane,
    CopyViExcludesCursor,
    CopyWrapNewline,
    CopyFollowsOutput,
    ExtendedKeysUnasked,
    FoldCursorEnters,
    FoldNotMoved,
    FoldRevealMissing,
    FoldKeyClash,
    CrumbsOuterOnly,
    OutlineFilterCase,
    MenuEnterNoUnfold,
    BlockHeaderOverText,
    PanelsNeverGiveWay,
    PaneFocusSwapped,
    ThemeChoiceNotApplied,
    OmarchyCardAlways,
    OmarchyDefaultOff,
    OmarchyDefaultWithoutFile,
    OmarchyOverridesChoice,
    OmarchySurfaceIsBackground,
    OmarchyAnsiSwapped,
    OmarchyCursorIsForeground,
    OmarchyCardWritesThemeDark,
    OmarchyNotLive,
    OmarchyGapResets,
    OmarchyWatchesMtime,
    OmarchyModeIgnored,
    OmarchyNoCascade,
    OmarchyBadSilent,
    OmarchyBadTakesAll,
    OmarchyNoSizeLimit,
    OmarchyOpensFifo,
    OmarchyPreviewSticks,
    OmarchyOverrideIgnored,
    OmarchySavedThemeFollows,
    OmarchyWritesState,
    OmarchyRingOnSaved,
    CornerDefaultNotChecked,
    CornerLiteral,
    CornerKindMissed,
    CornerRecordOnly,
    CornerDefaultRounds,
    CornerDefaultOffByOne,
    CornerScalesDots,
    CornerScalesTreeLines,
    CornerNotLive,
    CornerResetWritesDefault,
    CornerBadValueIsConfigError,
    CornerBadSilent,
    CornerSubtleFloor,
    CornerLogicalRounding,
    CornerRingRound,
    CornerPillScaled,
    PreviewSaves,
    FollowOffForcesDark,
    ColorResetDead,
    ExportOverwrites,
    SchemeNotApplied,
    ThemeCardsWide,
    ThemeGridFive,
    ThemePreviewCurrent,
    ThemeRingMissing,
    ThemeHoverPreviews,
    ThemeEveryCardStops,
    ThemeFocusRing,
    ThemeCardFixedRadius,
    ThemeDownOne,
    ThemeNarrowSix,
    ResetCountsPreview,
    ClickFocusUnsaved,
    TabCompletesNothing,
    ProgramKeysHeld,
    ChipsOverflow,
    ChipsStub,
    ChipsBidiRaw,
    ChangeRowsShort,
    ToolTabsWide,
    StickyWrongBlock,
    MetaOverflow,
    SettingsMoves,
    MiddleClickDead,
    StartupErrorHidden,
    ShellCompletionOff,
    TwoPanesAtStart,
    IdleNeedsYou,
    ConfigErrorNoFix,
    PaletteDropsFind,
    ComposeKeyToPane,
    ComposeEnterToAgent,
    ComposeAgentLaunchedOnly,
    ComposeSendsIntoQuestion,
    ComposeTypesUnbracketed,
    ComposeSendsToSecret,
    ComposeNoRecheck,
    ComposeKeysLeak,
    ComposePassesControls,
    ComposeTwoDrafts,
    ComposeSavesDraft,
    ComposeCoversTerminal,
    ComposeKeepsSentText,
    ComposeClaimsChecked,
    ComposeSpellsCode,
    ComposeWrapBreaks,
    ComposeUndoClears,
    ComposeCtrlDSingle,
    ComposeAltClickMoves,
    ComposeMoveLineCopies,
    ComposeFindNoWrap,
    ComposeFindTypesText,
    ComposeFindLeaks,
    ComposeEscClosesFirst,
    NavDropsPage,
    CloseButtonDead,
    RowsNoDividers,
    OpenSettingsFileDead,
    ScrimClickIgnored,
    DescriptionsCut,
    SettingsFixedSize,
    SettingsCornersSquare,
    ProgramNoticeIgnored,
    KittyImageHidden,
    ImageOffsetByOne,
    ImageStaysOnScroll,
    ImageDeleteIgnored,
    ImagePixelsPerPlacement,
    SessionWideNotice,
    HiddenPanesFetch,
    GatherAsks,
    HiddenAsks,
    /// A hidden pane asks for a frame on every new screen, as before hidden output stopped drawing.
    HiddenOutputRedraws,
    /// The status tick leaves out its unread check, so a hidden pane's output never marks its side tab.
    HiddenUnreadLost,
    /// A shell back at its prompt after a command finished in a tab not shown stays quiet instead of needing you.
    FinishedNotNeeds,
    /// Read by the API client itself (boltty-api), so attach and connect have them too: a compact row that does not
    /// cover its whole row is taken, and compact rows are asked for whether or not the server's hello offers them.
    SkipRowChecks,
    AlwaysRuns,
    AgentPoll,
    ExitPoll,
    WorkspacePoll,
    FollowSleepsWhenAhead,
    SplitTargetStale,
    /// A key's catch-up reads the workspace on the window's main connection and waits for it, as before its lane.
    CatchUpWaits,
    LaneEndsOnError,
    StatusPerPane,
    SplitLookFocusOnly,
    ImageChannelsSwapped,
    ImageLimitsOff,
    ImageIdleRedraw,
    PiProtocolOverwritten,
    Iterm2CursorStays,
    Iterm2HeightIgnored,
    Iterm2DownloadDrawn,
    Iterm2BadInputDrawn,
    Iterm2GifLastFrame,
    ScrimFaint,
    SegmentFlat,
    FontMenuDropsFamily,
    FontStepperUnbounded,
    CardsHidden,
    CardsBreathOn,
    CardControlsOverText,
    BlockStyleNotLive,
    BlocksRowMissing,
    ActionsStay,
    ActionsOverText,
    CopyUnmasked,
    RunAgainDead,
    AskAgentInPostAi,
    AskAgentNotSent,
    CardKeysDead,
    EchoOffTaken,
    NodeAnyArgv,
    NoEnterRecheck,
    SharedHistory,
    StripOnShell,
    BarTypesKey,
    PostaiHookBar,
    AgentStrip39,
    AgentCardOutOfTabOrder,
    ApprovalOnFocus,
    CardStealsFocus,
    AlwaysAllowPrefixMatch,
    PostaiShowsAgentStrip,
    TerminalSideEmpty,
    AgentRedrawAllRows,
    CrashKeepsCard,
    ShiftEnterSends,
    QueuedPromptSentAtOnce,
    TerminalCopyWrong,
    ToolOutputRaw,
    FallbackStrip39,
    StartInNewPane,
    AltEnterSamePane,
    ShellModeStartsAgent,
    PickerUnbound,
    PostaiAgentMode,
    PendingNotNeedsYou,
    TurnNotWorking,
    DoneStaysUnread,
    CrashNotFailed,
    StatusAgentsMiscounted,
    StatusNeedsSingular,
    StatusAgentsTwoItems,
    StatusAccessMiscounted,
    StatusAgentsInPostAi,
    ThemeNameWraps,
    ThemeNameNoEllipsis,
    KeyFieldBesideText,
    PromptNoPlaceholder,
    PromptBoxFixed,
    CardHideButton,
    ChangesMiscounted,
    ToolsAgentStateStale,
    AccessSwitchNoop,
    PostaiTabState,
    AgentRowModeSwapped,
    AdapterInstallButton,
    AcpCommandNotApplied,
    MissingFontKept,
    AcpCommandEmptyKept,
    AgentFieldOutOfTabOrder,
    PostaiAgentToolRows,
    TabSlotOwnMiddle,
    TabDotShifts,
    CountsIgnoreSetting,
    PaneRowsAlways,
    ReadHiddenTrees,
    ReadEveryChange,
    NoWatch,
    BlankWhileReading,
    RedrawUnseenChange,
    TickRawLook,
    EditorCaretOffRow,
    ImportedSchemesIgnored,
    KeyringNoticeChatgptOnly,
    PreviewPanelSticky,
    AllModeShowsMove,
    OldServerMoveEnabled,
    ReopenAllIgnored,
    /// After an update the window links its panes again one after another on its own thread.
    RelinkPerPane,
    /// A side tab reads a running command's pane as at its shell whenever the shell is the foreground program, as before.
    RunningCommandAtShell,
    /// The help panel's model name wraps inside its header, as before, instead of keeping to one line.
    HelpModelWraps,
    /// The panes never tell a program that asked for focus reports (DECSET 1004) that they gained or lost the
    /// keyboard, as before.
    NoFocusInOut,
    /// A window on the "system" theme stays dark whatever the desktop's colour scheme, as before.
    SystemThemeAlwaysDark,
    /// The editor menu's language server items stay enabled when the file has no server or it does not offer them.
    EditorMenuLspEnabled,
    /// A right-click outside the editor's selection leaves the cursor where it was.
    EditorMenuKeepsCursor,
    /// The editor menu's Toggle line comment selects every occurrence instead.
    EditorMenuItemMisfires,
    /// Esc does not close the editor menu.
    EditorMenuEscKeepsOpen,
    /// A Settings > Servers card's buttons sit beside its name and state, which shrink away, as before.
    ServerCardNameHidden,
    /// The side shell's bar writes its folder in full, the home folder too.
    SideFolderFullPath,
    /// The window's server watch refreshes its plan on the window's thread whenever a wait for a close runs out, and
    /// watches again only after that, so a close during the refresh waits for the window's thread.
    WatchHopsToWindow,
    /// Settings > Keys has no Rename tab row, as before.
    KeysNoRenameRow,
    /// A disabled control's label is drawn at full ink; its fill and edge are dimmed as usual.
    DisabledLabelFullInk,
    /// The client learns of a closed connection only when a request fails; the window looks for it once a tick.
    ClientNoCloseWatch,
    /// A line from the input bar whose send failed is not put back.
    InputClearedOnFailedSend,
    /// Keys typed into a program while the connection is down are not held for the reconnect.
    GapKeysDropped,
    /// The keys held during a reconnect go out twice.
    GapKeysTwice,
    /// A window that reconnects to the same server sends a bare hello, naming neither its client nor its window.
    WindowReconnectUnnamed,
    /// The closed windows list's buttons take presses outside what they draw.
    ClosedDialogHitMismatch,
    /// A window whose last tab was moved away from outside stays open (main_window.rs take_change).
    EmptiedWindowStays,
    /// A tab dragged in from another window is not moved when it is dropped.
    DragDropIgnored,
    /// A tab or project dragged out and dropped on nothing stays in its window.
    DropOnNothingIgnored,
    /// A tab is listed by its folder wherever the user put it.
    PlaceIgnored,
    /// A tab put elsewhere does not say which folder it works in.
    PlacedFolderHidden,
    /// A drag out of the window that is cancelled puts what it carried in a new window.
    DragCancelTearsOff,
    /// A drag from another window that is cancelled after this window accepted it moves the tab all the same.
    DragCancelStillMoves,
    /// A window takes a tab dragged from another server's window.
    DragAcceptsOtherInstance,
    /// The server keeps a window whose last tab a drag moved away, closed, instead of removing it.
    DragLastTabKeepsClosed,
    /// A drop the server refused (its move failed) stays accepted, so the drag's source hears it was taken.
    DropRefusalUnreported,
    /// A window ended by SIGTERM, SIGHUP or SIGINT leaves its group open (held for a window that is gone) instead of
    /// closing it, so the next window started makes a new group.
    SignalKeepsWindowOpen,
    /// A window starting with no window held counts an open group no window holds (one the server restored at its start)
    /// as held: it makes a new group, and the restored one closes 10 s later with the last session's tabs.
    RestoredWindowNotReclaimed,
    EndShellsWrongFocus,
    EndShellsNotDanger,
    FoldsSharedAcrossWindows,
    NumbersGlobal,
    SwitcherMissesOtherWindows,
    LightWindowNotGreyed,
    LightShowsAiCard,
    PaletteRestartResets,
    NewWindowDropsInstance,
    WindowOpensInPane,
    WindowViewAll,
    StatusGlobalRevision,
    SideTabsUncached,
    SideCacheKeyMissesState,
    /// Every frame lays out every tab of the title bar, as before they were cached (top_tabs.rs).
    TopTabsUncached,
    /// The key of the cached title-bar tabs leaves out their titles and states.
    TabKeyMissesState,
    ClosedWindowEndsShells,
    ServersPageMissing,
    ServersWrongCardOrder,
    RemoveEnabledWithPanes,
    AddDialogAcceptsBadName,
    ServersControlWrongHeight,
    ProfileDialogMissing,
    ResetWithoutAsk,
    ServersRestartAsksOrEnds,
    ServersResetWipesList,
    LightCursorPointer,
    RemoteLightNotGreyed,
    FilesHoldTheLook,
    IgnoredChildrenPlain,
    BrokenKeepsOldCount,
    StatusNoChanges,
    CountCut,
    ListNotFollowingFocus,
    BandEnterReverts,
    RevertWritesDisk,
    RawFileNames,
    ReadOnDrawThread,
    RenameOnCrossClick,
    FieldKeysToPane,
    OscOverwritesName,
    SecondLineBranch,
    WindowTitleAuto,
    NameWindowOnly,
    RenameNamesPanes,
    CursorArrowOnControls,
    FieldPointer,
    DisabledKeepsCursor,
    MouseModeIbeam,
    TabDragArrow,
    DividerArrow,
    AskSegmentMissing,
    AskRunsCommand,
    AskEscLosesQuestion,
    AskEscKeepsStream,
    AskErrorClearsQuestion,
    CodingStartsAgent,
    AskPutsProse,
    AskChipOutOfTabOrder,
    PostaiAskSegment,
    InputScrollsCommand,
    PostaiCallsModel,
    PanelRunsCard,
    HelpPanel260,
    PanelWindowWide,
    // The help panel in its own window (scripts/help-window).
    HelpwinNoButton,
    HelpwinStaysDocked,
    HelpwinNewThread,
    HelpwinPutLost,
    HelpwinNotFollowing,
    HelpwinHotkeyDocks,
    HelpwinPutbackLoses,
    HelpwinCloseClears,
    HelpwinSurvivesPostai,
    HelpwinRemoteOpens,
    HelpwinOwnTheme,
    HelpwinSquareCorners,
    HelpwinSizeForgotten,
    /// Moving a project between windows: each is told where it is read (project_move.rs, window_drag.rs).
    ProjectFilesStay,
    ProjectUnsavedLost,
    ProjectUndoMany,
    ProjectMovesBeforeFiles,
    ProjectJoinApart,
    ProjectNotFollowed,
    ProjectOtherMoves,
    ProjectTimeoutIgnored,
    ProjectUnfolds,
    ProjectDraftsLost,
    ProjectCancelLosesFiles,
    ProjectOnOldServer,
    /// `window_buttons` "desktop" shows all three buttons.
    FrameIgnoresDesktop,
    /// The window draws its own frame on a desktop that frames it.
    FrameOverFramed,
    /// A dialog over the window covers its buttons.
    FrameUnderDialogs,
    HelpwinRedraws,
    HelpwinRedrawsWithMain,
    /// The side shell behind a coding agent (scripts/side-shell), each named in its own check there.
    SideShellMissing,
    SideShellStealsSplit,
    SideShellRunsInAgent,
    SideShellFoldBroken,
    SideShellSigintHitsAgent,
    SideShellHideKills,
    SideShellPasswordLeaks,
    SideShellPasteAnswers,
    SideShellLogOnByDefault,
    SideShellLogUnmasked,
    SideShellVisibleToAgentApi,
    SideShellSendPressesEnter,
    SideShellSendUnmasked,
    SideShellSendDuringQuestion,
    SideShellAutoCd,
    SideShellClosesOnAgentExit,
    SideShellAcpSubmits,
    SideShellAgentOnly,
    SideShellPastePressesEnter,
    SideShellLabelSaysAgent,
    SideShellOpensAtPrompt,
    HelpwinIgnoresAnimations,
    HelpRunButton,
    PutInInputRuns,
    SentLineMissing,
    AskAboutUnattached,
    AskAboutFailedOnly,
    HelpRawControlBytes,
    HelpFenceLines,
    CardsAfterProse,
    StopKeyUnbound,
    StopLocalOnly,
    StopAfterSideFilter,
    StopAfterSettings,
    StopAfterPopover,
    StopAfterPalette,
    StopAfterAbout,
    StopAfterOpenFile,
    StopAfterFirstStart,
    PaletteStopNoop,
    StopKillsCommands,
    ToggleAllPanes,
    ToggleFirstPane,
    PaletteAccessNoop,
    ToggleRefusedAfterStop,
    StopStaleSwitches,
    StopNoNotice,
    ResumeNoop,
    HelpCardOutOfTabOrder,
    PostaiShowsHelp,
    NoGlyphFallback,
    FallbackUnscaled,
    FallbackAsPrimary,
    DefaultUsesFontconfig,
    MissingFontNoFallback,
    BundledSymbolsDropped,
    HunkBandMissing,
    ReviewNotOffered,
    EnterInTextAccepts,
    RejectWritesDisk,
    StaleAccepts,
    PostaiReview,
    NoReload,
    SaveOverConflict,
    SettingsRowLies,
    CodingFontDropped,
    LigaturesAlways,
    LigaturesNever,
    LigatureCursorCluster,
    LigatureSelectionCluster,
    LigaturesDefaultOn,
    RevertWholeFile,
    GitTicksMissing,
    FitPrimaryGlyphs,
    LoadAllFonts,
    LazyFontNotLoaded,
    TitleIconMissing,
    IconFromMaster,
    AppMenuDead,
    PaletteNoAbout,
    AboutVersionStale,
    AboutLogoMissing,
    AboutRawColours,
    AboutEscDead,
    AboutCreditMissing,
    AboutCopyrightMissing,
    /// The About dialog does not say what else the company makes.
    AboutMakerMissing,
    LogoEveryStart,
    LogoSettingIgnored,
    LogoReadsKey,
    LogoNoThen,
    /// Connect to host… has a default shortcut.
    ConnectShortcut,
    /// The host picker lists ssh config patterns (with * or ?).
    PickerPatternHosts,
    /// The host picker connects to a name ssh would read as an option.
    PickerPassesOption,
    /// A connection replaces the window it was asked from.
    ConnectInPlace,
    /// A remote window draws no host line above its side tabs.
    NoHostLine,
    /// A remote window with top tabs draws no host chip.
    TopTabsNoHost,
    /// Files and Changes stay on in a remote window.
    FilesOnRemote,
    /// ssh's hidden answer is drawn as typed.
    AnswerShown,
    /// Cancel while connecting closes the window and leaves ssh running.
    CancelLeavesSsh,
    /// The panes stay undimmed while the link is down.
    LostNotDimmed,
    /// Keys typed while the link is down reach the panes.
    KeysKeptWhileDown,
    /// The quiet retries run every second.
    RetryEverySecond,
    /// The panes stay dimmed once the link is back.
    BackNotUndimmed,
    /// A new server is reported as the same one.
    RestartSaidSame,
    /// The quiet retries go on asking ssh after it needed an answer.
    RetryAsks,
    /// Closing a remote window asks first.
    CloseAsks,
    /// Disconnect stops the host's server.
    DisconnectStopsServer,
    /// Stop server on HOST gives the keyboard to Stop server.
    StopDefaultStop,
    /// No server on the host is said as a plain failure.
    MissingSaidGeneric,
    /// The no-server dialog shows the old commands (a .tar.gz into ~/.local/bin and a user unit).
    InstallOldCommands,
    /// A remote window reads this computer's disk for Files, Changes and paths.
    LocalReads,
    /// --session leaves the window on the tab it opened with.
    SessionIgnored,
    /// A server too new for this window is connected to anyway.
    NewerTalks,
    /// An older server's missing parts are not said.
    OlderNotSaid,
    LogoAlwaysColour,
    LogoIgnoresAnimations,
    LogoAppearanceIgnored,
    LogoFirstSentToOldServer,
    LogoWrongArt,
    LogoPicks40,
    LogoColoursSwapped,
    LogoNeverStops,
    LogoCursorLeftHidden,
    LogoEveryTab,
    LogoResetWritesDefault,
    BuildNoticeOff,
    NoFocusReport,
    ResetKeepsValue,
    ResetShownAtDefault,
    PageResetClearsModels,
    ResetPageAll,
    DefaultTwice,
    RowResetWholeList,
    DisabledFullOpacity,
    LabelLow,
    SlowPaint,
    AiFeaturesOldLabel,
    AiFeaturesInverted,
    StaleLookFollowed,
    PlusOpensDialog,
    DisabledStillOpens,
    AiOffOffersAgents,
    ShownDiffersFromRun,
    MockupNameRule,
    ListRunsGitStatus,
    DialogRunsAdd,
    BolttyRunsWorktreeAdd,
    UnquotedBranch,
    UnquotedRepo,
    PosixQuotingInFish,
    TaskControlsKept,
    DashTaskAccepted,
    BidiRaw,
    AgentStartsAnyway,
    ReusesEmptyFolder,
    FolderCheckedOnce,
    DialogOpensUnfocused,
    DialogWrapperOutline,
    TabKeepsTyping,
    SpaceNotAChord,
    CardLetsMouseThrough,
    FieldDropsSpace,
    FieldClickDropsKeys,
    SecretCopies,
    RenameEndsOnDragOut,
    SplitIgnored,
    TemplateIgnored,
    OutsideProcessIgnored,
    HeldClickable,
    EnterRemoves,
    RemoveForces,
    RemoveDeletesBranch,
    BolttyRunsRemove,
    UnquotedRemove,
    StaleIgnoredList,
    ListRemembered,
    CloseRemovesWorktree,
    TaskQuotePosixOnly,
    TaskQuoteEnvShell,
    TaskQuoteUnknownAsPosix,
    TaskDashTyped,
    TaskControlsTyped,
    TaskTypedBeforePrompt,
    AgentTextToProgram,
    HistoryEnterRuns,
    HistoryIgnoresBinding,
    HistoryHandoverEnter,
    HistoryGrabsPrograms,
    HistoryListsSecrets,
    HistoryHidesByStars,
    HistoryShowsAgents,
    HistoryStartsInRepository,
    HistoryRanksMatches,
    HistoryCountsTwice,
    HistoryReadsOnDrawThread,
    HistoryPressesKeys,
    HistoryDeleteLeavesText,
    HistoryDeleteOneRun,
    /// The history panel's buttons do nothing when clicked.
    HistoryButtonsDead,
    /// Alt+V and its button switch, but the list keeps every server's runs.
    HistoryServerIgnored,
    /// A row does not say that its latest run was on another server.
    HistoryServerUnmarked,
    /// Alt+V and its button are offered with one server too.
    HistoryServerAlways,
    /// The delete question does not say that other servers' runs go too.
    HistoryServerDeleteSilent,
    /// The inputs offer nothing from the saved history.
    RecallSavedIgnored,
    /// Up offers the other panes' and saved commands before the pane's own.
    RecallSavedFirst,
    /// A command in several lists comes once for each.
    RecallRepeats,
    /// Up offers saved commands that hold a hidden secret, as stars.
    RecallOffersMasked,
    /// Up offers the saved commands agents ran.
    RecallOffersAgents,
    /// A window on a host offers this computer's saved commands.
    RecallRemoteLocalFile,
    /// Each key in the input reads the history file on the drawing thread.
    RecallReadsOnKey,
    /// A command deleted from the history is still offered.
    RecallKeepsDeleted,
    /// A walk with Up and Down changes when a list arrives or a command ends elsewhere.
    RecallLiveWalk,
    QuestionCountsWindow,
    RemoteHistoryLocalList,
    RemoteHistoryLocalDelete,
    RemoteHistoryOldSilent,
    RemoteHistoryLostSilent,
    RemoteHistoryLostLocal,
    RemoteHistoryLocalRepository,
    RemoteHistoryEndless,
    RemoteHistoryReadsOn,
    RemoteTabAsksLocalShell,
    RemoteHomeLocal,
    RemoteProjectsOnThisDisk,
    ProgramNoticeMarkup,
    TabUsesReportedFolder,
    TabUsesTitledShell,
    CardSkipped,
    CardAutoChoice,
    CardNotModal,
    CardNotSaved,
    EscTurnsOff,
    NoAnswerTurnsOff,
    ResetKeepsOff,
    CardRawColours,
    FoldedProjectHidden,
    HeaderSwitchesProject,
    RefoldOnSwitch,
    FoldedHidesWaiting,
    PaneRowClickDead,
    PaneRowsSingle,
    FilterCurrentProject,
    NumbersSkipFolded,
    LInTerminal,
    PickerNoWrite,
    SwitcherInListOrder,
    SwitchBeforeRelease,
    LinesWrongLevelColour,
    GuideOffHalfPixel,
    TurnRadius4,
    LinesFullOpacity,
    TraceRouteMissing,
    CardsDrawLines,
    OffDrawsLines,
    FoldsForgottenOnRestart,
    AiSettingNotWritten,
    KeyFieldRecordsText,
    TestConnectionNoList,
    PostaiAiPage,
    TimeoutIgnoresConfig,
    GroupByName,
    TreeIgnoresProject,
    FilesFollowSide,
    IndentTwelve,
    LineUnderName,
    ColourByDepthOff,
    TraceThroughClosed,
    FilesLinesFullOpacity,
    FilesRowOffersCards,
    FilesPickerWritesSide,
    SwitchFirstTab,
    SwitcherKeepsFold,
    SwitcherNeedsSingular,
    FoldedHidesNeeds,
    CountNeedsSingular,
    OffStillFilters,
    LabelRaw,
    TabStuckInGroup,
    PathClickNoCtrl,
    PathCwdGuess,
    OutsideWritable,
    ToolsLeftDefault,
    OrderIgnored,
    GiveWayBySide,
    OrderRowLive,
    /// The agent cards' faults (editor-plan 13.4, gate_agent_cards.py), read with [`Faults::is`].
    CardTypesKey,
    CardHookKeys,
    DoneSticks,
    Exit0Stopped,
    CardsUncapped,
    CardOrphan,
    CardStealsEnter,
    DesktopWhenFocused,
    DesktopActions,
    MarkupRaw,
    CardUnmasked,
    NoRate,
    SettingIgnored,
    PostaiCards,
    CardForFocusedPane,
    GreetingRowKept,
    PaintRowKept,
    FoldsMoved,
    MarkerWritten,
    AgentAddNotWritten,
    AgentRemoveWrongRow,
    AgentAddDropsAcp,
    AgentBlankWritten,
    AgentRowsCapped16,
    RestoreRowNotWritten,
    RestoreLayoutInGeneral,
    KeptRowsUngrouped,
    KeptRowsNotWritten,
    KeptRowsTakeAny,
    PageResetClearsAgents,
    TerminalColourNotWritten,
    ResetRemovesAllColours,
    SelectionShowsBlend,
    BadColourWritten,
    LineProgramsBadWritten,
    LineProgramsNotFollowed,
    LineProgramsEmptyKept,
    SchemeColourKeepsMark,
    PageResetKeepsTerminalColors,
    AnsiWriteZeroesOthers,
    ToolsWrittenInClickOrder,
    ToolsDefaultKept,
    OmarchyTerminalPickLeaves,
    OmarchyWindowPickLeaves,
    OmarchyResetLeaves,
    PageResetKeepsWindowColors,
    OmarchyRowResetLeaves,
    OmarchyRowResetEverywhere,
    OmarchyRowResetDropsCards,
    OmarchyRowResetShownFollowing,
    WindowNoReconnect,
    /// Escape in an editor's menu, field or card leaves it open and gives the keyboard to the terminal.
    EscapeLeavesPopup,
    /// A quick fix or the rename field keeps the keyboard a click gave it.
    EditorPopupKeepsKeyboard,
    /// The editor draws no second time when its text area changed size, so its last lines stay blank.
    EditorSizeWaits,
    /// The editor's git bars stand by line number, as if no line were folded.
    BarsIgnoreFolds,
    /// The editor's menus at the cursor open as if no line above it were folded.
    FoldPopupCountsLines,
    /// A settings file with a problem is said on standard error and in Settings only, not in the notice.
    ConfigProblemSilent,
    OpenStateFolderUnsaid,
    OpenSettingsFolderUnsaid,
    PrivateGroupSaid,
    /// The line that the session server runs another build stays after the server was updated.
    BuildLineStays,
    /// Settings does not say how many sessions have no handle.
    HandlesUncounted,
    /// The editor does not ask for completions again when a letter typed meanwhile made the answer an old one.
    CompletionAskedOnce,
    /// What the window reads while its connection is replaced leaves its failure on the status line.
    GapNoticeStays,
    /// A window that took its server for stopped does not notice that the same one answers again.
    LostStaysLost,
    /// A release X11 sends before a held key's repeat ends the hold, so the repeat counts as a second press.
    FakeReleaseCounts,
    /// A window whose last tab went ends at once, with the unsaved files of its editors.
    ExitLosesEditor,
    /// A long text in a field is not scrolled to its caret.
    FieldCaretOffScreen,
    /// What a field takes reaches the pane as well.
    FieldLeaksToPane,
    /// The pointer stays an arrow over a text field.
    FieldCursorArrow,
    /// Open file opens with the text, caret and selection it was closed with.
    FieldKeepsOldCaret,
    /// Text an input method hands over whole reaches no field.
    WholeTextLost,
    /// A pane whose connection was lost never opens it again (the client then gives an interrupted read up, too).
    PaneLinkStaysLost,
    PaletteNoAsk,
    DragCrossesProjects,
    DragEscIgnored,
    DropLineOffByOne,
    OrderNotKept,
    HeaderDropsInside,
    FoldsLostOnMove,
    KeyCrossesProjects,
    EmptyProjectShown,
    FocusLossIgnored,
    DragShowsTab,
    OtherDraggable,
    FilterIgnored,
    PaneKeyToProgram,
    TopTabsKeyEaten,
    NoEdgeScroll,
    /// A pane's question card takes the keyboard as it shows.
    CardTakesKeys,
    /// "Keep" to a looser config file leaves the file as it is.
    KeepNotWritten,
    /// Settings writes `pane_commands` and sends the server no yes.
    SettingsNoConfirm,
    /// Classic panes (main_window/classic_pane.rs), each named in its own check there.
    ClassicSwitchMissing,
    ClassicLineStays,
    ClassicRestartsShell,
    ClassicKeepsAccess,
    ClassicAccessEnabled,
    ClassicPaletteEnabled,
    ClassicWindowWide,
    ClassicOffAccessOn,
    ClassicPaletteRowMissing,
    ClassicMenuFirstPane,
    ClassicSettingIgnored,
    ClassicWritesSetting,
    ClassicNotRestored,
    ChipsBordered,
    SwitchInChip,
    PaneSwitchesOverflow,
    /// The chip row's switch words go before the folder, branch and program chips give way.
    ChipWordsGoFirst,
    /// An agent's tool rows keep their bordered box and draw no icon of their kind.
    ToolRowsBoxed,
    /// The Blocks message field gets an outer ring around its own edge again.
    MessageFieldDoubleRing,
    /// The Blocks message field stays while the compose box is open.
    MessageFieldWithCompose,
    /// The agent strip's Compose button keeps the outlined button's height.
    ComposeTallerThanSwitcher,
    /// The Changes tool draws its status letters and counts in the plain text colours.
    ChangeColoursPlain,
    /// The editor's review bar cuts its text at the last character that fits, mid-word.
    ReviewTextMidWord,
    /// The editor's review bar always draws its position words whole; only the text gives way.
    ReviewPositionNeverShrinks,
    /// The editor's review bar cuts its text first, and shrinks the position words only once the text has no room.
    ReviewTextCutFirst,
    /// The review bar's position words in their numbers form have no tooltip.
    ReviewPositionNoTooltip,
    /// The review bar's buttons give way with the text, their labels cut.
    ReviewButtonsLoseLabels,
    /// The editor's active tab keeps its ring around the plate.
    EditorTabPillBorder,
    /// A block's meta row draws its bare duration at rest.
    DurationBare,
    /// The window waits for each pane's update threads in turn when it closes.
    CloseWaitsForLinks,
    /// A slow change-count tree waits only the minimum interval instead of backing off.
    SlowTreeNoWait,
    /// Each change-count read runs on whichever background thread is free instead of the one thread it has.
    ReadsOnWorkers,
    /// The side tabs are not told when the change counts are switched on or off in an open window.
    CountsSwitchUnseen,
    /// The side tabs are not told when the corner roundness changes in an open window.
    CornerStepUnseen,
    /// A side tab's close button closes the panes its tab had when the row was drawn, and a kept row is not told that its
    /// tab was replaced by one that looks the same.
    SideCloseRemembers,
    /// Change-count totals walk the file list on every call and drop replaced lists on the window's thread.
    TotalsEveryFrame,
    /// Keeps the default open-files soft limit instead of raising it at start.
    OpenFilesDefault,
    /// Two visible switchers with the same group name share one sliding plate animation.
    PlatesShared,
    /// Any side-tab change invalidates every row's cache key instead of only the changed row.
    SideRowKeyShared,
    /// Raw pointer coordinates stay in the shared side-tabs cache key.
    SidePointerInKey,
    /// Recomputes side data and formats the full `{:?}` cache key on every frame.
    SideKeyEveryFrame,
    /// Working badges freeze after one step instead of advancing 4 steps a second.
    BadgeFrozen,
    /// Bring back coding agents: a choice of its menu writes nothing.
    RestoreAgentsRowNotWritten,
    /// Start this again after a restart says it was done and writes nothing.
    ProgramToggleNotWritten,
    /// Start this again after a restart is never greyed.
    GreyedProgramAdded,
    /// A fill button stays by a field that holds text.
    FillOverText,
    /// A fill button writes both of the agent's resume fields.
    FillWritesBoth,
    /// A fill button also starts the agent.
    FillStartsAgent,
}

impl Faults {
    /// The fault of that name, or none for any other name.
    pub fn from_name(name: &str) -> Self {
        match name {
            "classic-switch-missing" => Self::ClassicSwitchMissing,
            "classic-line-stays" => Self::ClassicLineStays,
            "classic-restarts-shell" => Self::ClassicRestartsShell,
            "classic-keeps-access" => Self::ClassicKeepsAccess,
            "classic-access-enabled" => Self::ClassicAccessEnabled,
            "classic-palette-enabled" => Self::ClassicPaletteEnabled,
            "classic-window-wide" => Self::ClassicWindowWide,
            "classic-off-access-on" => Self::ClassicOffAccessOn,
            "classic-palette-row-missing" => Self::ClassicPaletteRowMissing,
            "classic-menu-first-pane" => Self::ClassicMenuFirstPane,
            "classic-setting-ignored" => Self::ClassicSettingIgnored,
            "classic-writes-setting" => Self::ClassicWritesSetting,
            "classic-not-restored" => Self::ClassicNotRestored,
            "chips-bordered" => Self::ChipsBordered,
            "switch-in-chip" => Self::SwitchInChip,
            "pane-switches-overflow" => Self::PaneSwitchesOverflow,
            "chip-words-go-first" => Self::ChipWordsGoFirst,
            "motion-clock-ignored" => Self::MotionClockIgnored,
            "switch-knob-linear" => Self::SwitchKnobLinear,
            "state-waits-for-motion" => Self::StateWaitsForMotion,
            "reverse-from-end" => Self::ReverseFromEnd,
            "segment-plate-snaps" => Self::SegmentPlateSnaps,
            "field-ring-snaps" => Self::FieldRingSnaps,
            "check-mark-snaps" => Self::CheckMarkSnaps,
            "caret-glide-snaps" => Self::CaretGlideSnaps,
            "caret-blink-cuts" => Self::CaretBlinkCuts,
            "caret-glide-stalls" => Self::CaretGlideStalls,
            "caret-cell-drift" => Self::CaretCellDrift,
            "menu-scaled" => Self::MenuScaled,
            "menu-out-slow" => Self::MenuOutSlow,
            "dialog-scrim-apart" => Self::DialogScrimApart,
            "fold-stretches" => Self::FoldStretches,
            "fold-snaps" => Self::FoldSnaps,
            "card-no-slide" => Self::CardNoSlide,
            "pane-reflows-each-frame" => Self::PaneReflowsEachFrame,
            "hover-rows-snap" => Self::HoverRowsSnap,
            "motion-while-off" => Self::MotionWhileOff,
            "motion-never-stops" => Self::MotionNeverStops,
            "motion-while-unfocused" => Self::MotionWhileUnfocused,
            "close-fade-keeps-last-frame" => Self::CloseFadeKeepsLastFrame,
            "smooth-row-default-off" => Self::SmoothRowDefaultOff,
            "smooth-reset-writes-default" => Self::SmoothResetWritesDefault,
            "terminal-scroll-jumps" => Self::TerminalScrollJumps,
            "scroll-settles-between-lines" => Self::ScrollSettlesBetweenLines,
            "selection-shifted-after-glide" => Self::SelectionShiftedAfterGlide,
            "output-glides" => Self::OutputGlides,
            "touchpad-glides" => Self::TouchpadGlides,
            "list-scroll-jumps" => Self::ListScrollJumps,
            "list-step-differs" => Self::ListStepDiffers,
            "page-key-jumps" => Self::PageKeyJumps,
            "smooth-off-glides" => Self::SmoothOffGlides,
            "smooth-ignores-animations" => Self::SmoothIgnoresAnimations,
            "scroll-never-settles" => Self::ScrollNeverSettles,
            "signin-without-keyring" => Self::SigninWithoutKeyring,
            "late-status-overwrites" => Self::LateStatusOverwrites,
            "accounts-page-last" => Self::AccountsPageLast,
            "ai-help-lists-all-models" => Self::AiHelpListsAllModels,
            "card-open-lists-models" => Self::CardOpenListsModels,
            "cards-reordered" => Self::CardsReordered,
            "chatgpt-on-every-card" => Self::ChatgptOnEveryCard,
            "consent-default-open" => Self::ConsentDefaultOpen,
            "consent-opens-listener" => Self::ConsentOpensListener,
            "dialog-wider-than-window" => Self::DialogWiderThanWindow,
            "empty-key-saved" => Self::EmptyKeySaved,
            "keep-removes-models" => Self::KeepRemovesModels,
            "key-fallback-file" => Self::KeyFallbackFile,
            "key-field-plain" => Self::KeyFieldPlain,
            "key-in-config" => Self::KeyInConfig,
            "key-in-log" => Self::KeyInLog,
            "key-in-record" => Self::KeyInRecord,
            "key-per-model" => Self::KeyPerModel,
            "key-shown-after-save" => Self::KeyShownAfterSave,
            "legacy-key-migrated" => Self::LegacyKeyMigrated,
            "open-tests-keys" => Self::OpenTestsKeys,
            "plan-note-missing" => Self::PlanNoteMissing,
            "postai-accounts-page" => Self::PostaiAccountsPage,
            "remove-clears-other-provider" => Self::RemoveClearsOtherProvider,
            "remove-focus-on-remove" => Self::RemoveFocusOnRemove,
            "remove-keeps-item" => Self::RemoveKeepsItem,
            "remote-window-sends-ai-ops" => Self::RemoteWindowSendsAiOps,
            "reset-page-offered" => Self::ResetPageOffered,
            "signin-in-remote-window" => Self::SigninInRemoteWindow,
            "model-rows-merged" => Self::ModelRowsMerged,
            "chip-short-name" => Self::ChipShortName,
            "key-removal-takes-signin" => Self::KeyRemovalTakesSignin,
            "preview-own-composer" => Self::PreviewOwnComposer,
            "page-reset-clears-prompts" => Self::PageResetClearsPrompts,
            "signout-asks-nothing" => Self::SignoutAsksNothing,
            "signin-remote-enabled" => Self::SigninRemoteEnabled,
            "paste-error-hidden" => Self::PasteErrorHidden,
            "agent-gets-prompt" => Self::AgentGetsPrompt,
            "signin-card-alive-without-keyring" => Self::SigninCardAliveWithoutKeyring,
            "window-row-missing" => Self::WindowRowMissing,
            "window-source-wrong" => Self::WindowSourceWrong,
            "field-overwrites-on-error" => Self::FieldOverwritesOnError,
            "share-wrong" => Self::ShareWrong,
            "share-without-counters" => Self::ShareWithoutCounters,
            "notice-sends-question" => Self::NoticeSendsQuestion,
            "notice-no-button" => Self::NoticeNoButton,
            "compact-now-dead" => Self::CompactNowDead,
            "line-missing" => Self::LineMissing,
            "line-text-wrong" => Self::LineTextWrong,
            "token-row-no-401" => Self::TokenRowNo401,
            "hit-larger" => Self::HitLarger,
            "press-fires" => Self::PressFires,
            "tab-skip" => Self::TabSkip,
            "border-2px" => Self::BorderTwoPixels,
            "popover-over-opener" => Self::PopoverOverOpener,
            "esc-loses-focus" => Self::EscLosesFocus,
            "palette-no-run" => Self::PaletteNoRun,
            "save-not-written" => Self::SaveNotWritten,
            "marker-stays" => Self::MarkerStays,
            "syntax-off-by-one" => Self::SyntaxOffByOne,
            "close-drops-pending" => Self::CloseDropsPending,
            "hide-asks" => Self::HideAsks,
            "hide-x-closes" => Self::HideXCloses,
            "palette-hide-closes" => Self::PaletteHideCloses,
            "show-loses-active" => Self::ShowLosesActive,
            "hide-drops-dirty" => Self::HideDropsDirty,
            "show-loses-place" => Self::ShowLosesPlace,
            "open-stays-hidden" => Self::OpenStaysHidden,
            "show-button-always" => Self::ShowButtonAlways,
            "guard-skips-hidden" => Self::GuardSkipsHidden,
            "last-tab-hides" => Self::LastTabHides,
            "running-closes" => Self::RunningCloses,
            "shade-covers-all" => Self::ShadeCoversAll,
            "jobs-ignored" => Self::JobsIgnored,
            "any-listed-silences" => Self::AnyListedSilences,
            "idle-asks" => Self::IdleAsks,
            "list-by-prefix" => Self::ListByPrefix,
            "list-by-title" => Self::ListByTitle,
            "idle-agent-closes" => Self::IdleAgentCloses,
            "blocks-agent-ignored" => Self::BlocksAgentIgnored,
            "one-question-per-pane" => Self::OneQuestionPerPane,
            "idle-listed" => Self::IdleListed,
            "key-unasked" => Self::KeyUnasked,
            "menu-unasked" => Self::MenuUnasked,
            "palette-unasked" => Self::PaletteUnasked,
            "side-x-unasked" => Self::SideXUnasked,
            "title-x-unasked" => Self::TitleXUnasked,
            "enter-closes" => Self::EnterCloses,
            "repeat-closes" => Self::RepeatCloses,
            "second-press-ignored" => Self::SecondPressIgnored,
            "early-press-closes" => Self::EarlyPressCloses,
            "keys-pass-through" => Self::KeysPassThrough,
            "mouse-passes-through" => Self::MousePassesThrough,
            "trusts-prompt-marks" => Self::TrustsPromptMarks,
            "closes-when-finished" => Self::ClosesWhenFinished,
            "closes-focused-instead" => Self::ClosesFocusedInstead,
            "question-outlives-pane" => Self::QuestionOutlivesPane,
            "stale-view" => Self::StaleView,
            "silent-server-closes" => Self::SilentServerCloses,
            "stop-held-by-question" => Self::StopHeldByQuestion,
            "window-close-asks" => Self::WindowCloseAsks,
            "window-close-kills" => Self::WindowCloseKills,
            "exit-asks" => Self::ExitAsks,
            "socket-close-asks" => Self::SocketCloseAsks,
            "last-pane-kept-running" => Self::LastPaneKeptRunning,
            "list-ignored" => Self::ListIgnored,
            "answer-remembered" => Self::AnswerRemembered,
            "buttons-pushed-out" => Self::ButtonsPushedOut,
            "draft-ignored" => Self::DraftIgnored,
            "empty-draft-asks" => Self::EmptyDraftAsks,
            "draft-ignores-setting" => Self::DraftIgnoresSetting,
            "window-draft-ignored" => Self::WindowDraftIgnored,
            "window-lists-commands" => Self::WindowListsCommands,
            "hidden-draft-forgotten" => Self::HiddenDraftForgotten,
            "field-keyboard-to-pane" => Self::FieldKeyboardToPane,
            "pane-keyboard-kept" => Self::PaneKeyboardKept,
            "keyboard-leaves-side-filter" => Self::KeyboardLeavesSideFilter,
            "filter-cleared-on-change" => Self::FilterClearedOnChange,
            "keyboard-leaves-switcher" => Self::KeyboardLeavesSwitcher,
            "keyboard-leaves-palette" => Self::KeyboardLeavesPalette,
            "keyboard-leaves-history" => Self::KeyboardLeavesHistory,
            "keyboard-leaves-compose" => Self::KeyboardLeavesCompose,
            "open-file-closed-on-change" => Self::OpenFileClosedOnChange,
            "keyboard-leaves-find-bar" => Self::KeyboardLeavesFindBar,
            "keyboard-leaves-help" => Self::KeyboardLeavesHelp,
            "keyboard-leaves-editor" => Self::KeyboardLeavesEditor,
            "keyboard-leaves-settings" => Self::KeyboardLeavesSettings,
            "finished-pane-takes-keyboard" => Self::FinishedPaneTakesKeyboard,
            "hidden-field-keeps-keyboard" => Self::HiddenFieldKeepsKeyboard,
            "keyboard-leaves-rename" => Self::KeyboardLeavesRename,
            "rename-saved-on-change" => Self::RenameSavedOnChange,
            "rename-follows-index" => Self::RenameFollowsIndex,
            "rename-row-not-drawn" => Self::RenameRowNotDrawn,
            "rename-folded-opens-field" => Self::RenameFoldedOpensField,
            "question-keeps-keyboard" => Self::QuestionKeepsKeyboard,
            "wm-close-unguarded" => Self::WmCloseUnguarded,
            "title-x-unguarded" => Self::TitleXUnguarded,
            "side-x-unguarded" => Self::SideXUnguarded,
            "close-pane-unguarded" => Self::ClosePaneUnguarded,
            "palette-close-unguarded" => Self::PaletteCloseUnguarded,
            "pane-finished-unguarded" => Self::PaneFinishedUnguarded,
            "cancel-after-exit-no-shell" => Self::CancelAfterExitNoShell,
            "one-question-for-all" => Self::OneQuestionForAll,
            "other-close-asks" => Self::OtherCloseAsks,
            "guard-follows-setting" => Self::GuardFollowsSetting,
            "saved-still-asks" => Self::SavedStillAsks,
            "files-after-command" => Self::FilesAfterCommand,
            "gutter-short" => Self::GutterShort,
            "editor-full-relayout" => Self::EditorFullRelayout,
            "escapes-raw" => Self::EscapesRaw,
            "ime-stub" => Self::ImeStub,
            "blink-redraws-all" => Self::BlinkRedrawsAll,
            "comments-old-grey" => Self::CommentsOldGrey,
            "preview-never" => Self::PreviewNever,
            "limit-not-live" => Self::LimitNotLive,
            "completion-unfiltered" => Self::CompletionUnfiltered,
            "hover-raw-markdown" => Self::HoverRawMarkdown,
            "diag-off-by-one" => Self::DiagOffByOne,
            "rename-writes-disk" => Self::RenameWritesDisk,
            "missing-silent" => Self::MissingSilent,
            "notice-every-file" => Self::NoticeEveryFile,
            "crash-blocks" => Self::CrashBlocks,
            "slow-blocks" => Self::SlowBlocks,
            "format-waits-forever" => Self::FormatWaitsForever,
            "definition-peeks" => Self::DefinitionPeeks,
            "problems-stale" => Self::ProblemsStale,
            "quickfix-runs-local" => Self::QuickfixRunsLocal,
            "side-width" => Self::SideWidth,
            "tab-switch-unsaved" => Self::TabSwitchUnsaved,
            "group-by-name" => Self::GroupByName,
            "tree-ignores-project" => Self::TreeIgnoresProject,
            "files-follow-side" => Self::FilesFollowSide,
            "indent-12" => Self::IndentTwelve,
            "line-under-name" => Self::LineUnderName,
            "colour-by-depth-off" => Self::ColourByDepthOff,
            "trace-through-closed" => Self::TraceThroughClosed,
            "files-lines-full-opacity" => Self::FilesLinesFullOpacity,
            "files-row-offers-cards" => Self::FilesRowOffersCards,
            "files-picker-writes-side" => Self::FilesPickerWritesSide,
            "reset-keeps-key" => Self::ResetKeepsValue,
            "switch-first-tab" => Self::SwitchFirstTab,
            "switcher-keeps-fold" => Self::SwitcherKeepsFold,
            "switcher-needs-singular" => Self::SwitcherNeedsSingular,
            "folded-hides-needs" => Self::FoldedHidesNeeds,
            "count-needs-singular" => Self::CountNeedsSingular,
            "off-still-filters" => Self::OffStillFilters,
            "label-raw" => Self::LabelRaw,
            "tab-stuck-in-group" => Self::TabStuckInGroup,
            "path-click-no-ctrl" => Self::PathClickNoCtrl,
            "path-cwd-guess" => Self::PathCwdGuess,
            "outside-writable" => Self::OutsideWritable,
            "tools-left-default" => Self::ToolsLeftDefault,
            "order-ignored" => Self::OrderIgnored,
            "give-way-by-side" => Self::GiveWayBySide,
            "order-row-live" => Self::OrderRowLive,
            "card-types-key" => Self::CardTypesKey,
            "card-hook-keys" => Self::CardHookKeys,
            "done-sticks" => Self::DoneSticks,
            "exit0-stopped" => Self::Exit0Stopped,
            "cards-uncapped" => Self::CardsUncapped,
            "card-orphan" => Self::CardOrphan,
            "card-steals-enter" => Self::CardStealsEnter,
            "desktop-when-focused" => Self::DesktopWhenFocused,
            "desktop-actions" => Self::DesktopActions,
            "markup-raw" => Self::MarkupRaw,
            "card-unmasked" => Self::CardUnmasked,
            "no-rate" => Self::NoRate,
            "setting-ignored" => Self::SettingIgnored,
            "postai-cards" => Self::PostaiCards,
            "card-for-focused-pane" => Self::CardForFocusedPane,
            "settings-button-dead" => Self::SettingsButtonDead,
            "post-ai-ignored" => Self::PostAiIgnored,
            "status-line-not-live" => Self::StatusLineNotLive,
            "first-key-to-shell" => Self::FirstKeyToShell,
            "scroll-keys-dead" => Self::ScrollKeysDead,
            "copy-mode-off-ignored" => Self::CopyModeOffIgnored,
            "session-setting-ignored" => Self::SessionSettingIgnored,
            "copy-keys-reach-pane" => Self::CopyKeysReachPane,
            "copy-vi-excludes-cursor" => Self::CopyViExcludesCursor,
            "copy-wrap-newline" => Self::CopyWrapNewline,
            "copy-follows-output" => Self::CopyFollowsOutput,
            "extended-keys-unasked" => Self::ExtendedKeysUnasked,
            "fold-cursor-enters" => Self::FoldCursorEnters,
            "fold-not-moved" => Self::FoldNotMoved,
            "fold-reveal-missing" => Self::FoldRevealMissing,
            "fold-key-clash" => Self::FoldKeyClash,
            "crumbs-outer-only" => Self::CrumbsOuterOnly,
            "outline-filter-case" => Self::OutlineFilterCase,
            "menu-enter-no-unfold" => Self::MenuEnterNoUnfold,
            "block-header-over-text" => Self::BlockHeaderOverText,
            "panels-never-give-way" => Self::PanelsNeverGiveWay,
            "pane-focus-swapped" => Self::PaneFocusSwapped,
            "theme-choice-not-applied" => Self::ThemeChoiceNotApplied,
            "omarchy-card-always" => Self::OmarchyCardAlways,
            "omarchy-default-off" => Self::OmarchyDefaultOff,
            "omarchy-default-without-file" => Self::OmarchyDefaultWithoutFile,
            "omarchy-overrides-choice" => Self::OmarchyOverridesChoice,
            "omarchy-surface-is-background" => Self::OmarchySurfaceIsBackground,
            "omarchy-ansi-swapped" => Self::OmarchyAnsiSwapped,
            "omarchy-cursor-is-foreground" => Self::OmarchyCursorIsForeground,
            "omarchy-card-writes-theme-dark" => Self::OmarchyCardWritesThemeDark,
            "omarchy-not-live" => Self::OmarchyNotLive,
            "omarchy-gap-resets" => Self::OmarchyGapResets,
            "omarchy-watches-mtime" => Self::OmarchyWatchesMtime,
            "omarchy-mode-ignored" => Self::OmarchyModeIgnored,
            "omarchy-no-cascade" => Self::OmarchyNoCascade,
            "omarchy-bad-silent" => Self::OmarchyBadSilent,
            "omarchy-bad-takes-all" => Self::OmarchyBadTakesAll,
            "omarchy-no-size-limit" => Self::OmarchyNoSizeLimit,
            "omarchy-opens-fifo" => Self::OmarchyOpensFifo,
            "omarchy-preview-sticks" => Self::OmarchyPreviewSticks,
            "omarchy-override-ignored" => Self::OmarchyOverrideIgnored,
            "omarchy-saved-theme-follows" => Self::OmarchySavedThemeFollows,
            "omarchy-writes-state" => Self::OmarchyWritesState,
            "omarchy-ring-on-saved" => Self::OmarchyRingOnSaved,
            "corner-default-not-checked" => Self::CornerDefaultNotChecked,
            "corner-literal" => Self::CornerLiteral,
            "corner-kind-missed" => Self::CornerKindMissed,
            "corner-record-only" => Self::CornerRecordOnly,
            "corner-default-rounds" => Self::CornerDefaultRounds,
            "corner-default-off-by-one" => Self::CornerDefaultOffByOne,
            "corner-scales-dots" => Self::CornerScalesDots,
            "corner-scales-tree-lines" => Self::CornerScalesTreeLines,
            "corner-not-live" => Self::CornerNotLive,
            "corner-reset-writes-default" => Self::CornerResetWritesDefault,
            "corner-bad-value-is-config-error" => Self::CornerBadValueIsConfigError,
            "corner-bad-silent" => Self::CornerBadSilent,
            "corner-subtle-floor" => Self::CornerSubtleFloor,
            "corner-logical-rounding" => Self::CornerLogicalRounding,
            "corner-ring-round" => Self::CornerRingRound,
            "corner-pill-scaled" => Self::CornerPillScaled,
            "preview-saves" => Self::PreviewSaves,
            "follow-off-forces-dark" => Self::FollowOffForcesDark,
            "color-reset-dead" => Self::ColorResetDead,
            "export-overwrites" => Self::ExportOverwrites,
            "scheme-not-applied" => Self::SchemeNotApplied,
            // The theme cards (Settings > Appearance), read with `is`.
            "theme-cards-wide" => Self::ThemeCardsWide,
            "theme-grid-five" => Self::ThemeGridFive,
            "theme-preview-current" => Self::ThemePreviewCurrent,
            "theme-ring-missing" => Self::ThemeRingMissing,
            "theme-hover-previews" => Self::ThemeHoverPreviews,
            "theme-every-card-stops" => Self::ThemeEveryCardStops,
            "theme-focus-ring" => Self::ThemeFocusRing,
            "theme-card-fixed-radius" => Self::ThemeCardFixedRadius,
            "theme-down-one" => Self::ThemeDownOne,
            "theme-narrow-six" => Self::ThemeNarrowSix,
            "reset-counts-preview" => Self::ResetCountsPreview,
            "click-focus-unsaved" => Self::ClickFocusUnsaved,
            "tab-completes-nothing" => Self::TabCompletesNothing,
            "program-keys-held" => Self::ProgramKeysHeld,
            "chips-overflow" => Self::ChipsOverflow,
            "chips-stub" => Self::ChipsStub,
            "chips-bidi-raw" => Self::ChipsBidiRaw,
            "change-rows-short" => Self::ChangeRowsShort,
            "tool-tabs-wide" => Self::ToolTabsWide,
            "sticky-wrong-block" => Self::StickyWrongBlock,
            "meta-overflow" => Self::MetaOverflow,
            "settings-moves" => Self::SettingsMoves,
            "middle-click-dead" => Self::MiddleClickDead,
            "startup-error-hidden" => Self::StartupErrorHidden,
            "shell-completion-off" => Self::ShellCompletionOff,
            "two-panes-at-start" => Self::TwoPanesAtStart,
            "idle-needs-you" => Self::IdleNeedsYou,
            "config-error-no-fix" => Self::ConfigErrorNoFix,
            "palette-drops-find" => Self::PaletteDropsFind,
            "compose-key-to-pane" => Self::ComposeKeyToPane,
            "compose-enter-to-agent" => Self::ComposeEnterToAgent,
            "compose-agent-launched-only" => Self::ComposeAgentLaunchedOnly,
            "compose-sends-into-question" => Self::ComposeSendsIntoQuestion,
            "compose-types-unbracketed" => Self::ComposeTypesUnbracketed,
            "compose-sends-to-secret" => Self::ComposeSendsToSecret,
            "compose-no-recheck" => Self::ComposeNoRecheck,
            "compose-keys-leak" => Self::ComposeKeysLeak,
            "compose-passes-controls" => Self::ComposePassesControls,
            "compose-two-drafts" => Self::ComposeTwoDrafts,
            "compose-saves-draft" => Self::ComposeSavesDraft,
            "compose-covers-terminal" => Self::ComposeCoversTerminal,
            "compose-keeps-sent-text" => Self::ComposeKeepsSentText,
            "compose-claims-checked" => Self::ComposeClaimsChecked,
            "compose-spells-code" => Self::ComposeSpellsCode,
            "compose-wrap-breaks" => Self::ComposeWrapBreaks,
            "compose-undo-clears" => Self::ComposeUndoClears,
            "compose-ctrl-d-single" => Self::ComposeCtrlDSingle,
            "compose-alt-click-moves" => Self::ComposeAltClickMoves,
            "compose-move-line-copies" => Self::ComposeMoveLineCopies,
            "compose-find-no-wrap" => Self::ComposeFindNoWrap,
            "compose-find-types-text" => Self::ComposeFindTypesText,
            "compose-find-leaks" => Self::ComposeFindLeaks,
            "compose-esc-closes-first" => Self::ComposeEscClosesFirst,
            "nav-drops-page" => Self::NavDropsPage,
            "close-button-dead" => Self::CloseButtonDead,
            "rows-no-dividers" => Self::RowsNoDividers,
            "open-settings-file-dead" => Self::OpenSettingsFileDead,
            "scrim-click-ignored" => Self::ScrimClickIgnored,
            "descriptions-cut" => Self::DescriptionsCut,
            "settings-fixed-size" => Self::SettingsFixedSize,
            "settings-corners-square" => Self::SettingsCornersSquare,
            "program-notice-ignored" => Self::ProgramNoticeIgnored,
            "kitty-image-hidden" => Self::KittyImageHidden,
            "image-offset-by-one" => Self::ImageOffsetByOne,
            "image-stays-on-scroll" => Self::ImageStaysOnScroll,
            "image-delete-ignored" => Self::ImageDeleteIgnored,
            "image-pixels-per-placement" => Self::ImagePixelsPerPlacement,
            "session-wide-notice" => Self::SessionWideNotice,
            "hidden-panes-fetch" => Self::HiddenPanesFetch,
            "gather-asks" => Self::GatherAsks,
            "hidden-asks" => Self::HiddenAsks,
            "hidden-output-redraws" => Self::HiddenOutputRedraws,
            "hidden-unread-lost" => Self::HiddenUnreadLost,
            "finished-not-needs" => Self::FinishedNotNeeds,
            "skip-row-checks" => Self::SkipRowChecks,
            "always-runs" => Self::AlwaysRuns,
            "agent-poll" => Self::AgentPoll,
            "exit-poll" => Self::ExitPoll,
            "workspace-poll" => Self::WorkspacePoll,
            "follow-sleeps-when-ahead" => Self::FollowSleepsWhenAhead,
            "split-target-stale" => Self::SplitTargetStale,
            "catch-up-waits" => Self::CatchUpWaits,
            "lane-ends-on-error" => Self::LaneEndsOnError,
            "status-per-pane" => Self::StatusPerPane,
            "split-look-focus-only" => Self::SplitLookFocusOnly,
            "image-channels-swapped" => Self::ImageChannelsSwapped,
            "image-limits-off" => Self::ImageLimitsOff,
            "image-idle-redraw" => Self::ImageIdleRedraw,
            "pi-protocol-overwritten" => Self::PiProtocolOverwritten,
            "iterm2-cursor-stays" => Self::Iterm2CursorStays,
            "iterm2-height-ignored" => Self::Iterm2HeightIgnored,
            "iterm2-download-drawn" => Self::Iterm2DownloadDrawn,
            "iterm2-bad-input-drawn" => Self::Iterm2BadInputDrawn,
            "iterm2-gif-last-frame" => Self::Iterm2GifLastFrame,
            "scrim-faint" => Self::ScrimFaint,
            "segment-flat" => Self::SegmentFlat,
            "font-menu-drops-family" => Self::FontMenuDropsFamily,
            "font-stepper-unbounded" => Self::FontStepperUnbounded,
            "cards-hidden" => Self::CardsHidden,
            "cards-breath-on" => Self::CardsBreathOn,
            "card-controls-over-text" => Self::CardControlsOverText,
            "block-style-not-live" => Self::BlockStyleNotLive,
            "blocks-row-missing" => Self::BlocksRowMissing,
            "actions-stay" => Self::ActionsStay,
            "actions-over-text" => Self::ActionsOverText,
            "copy-unmasked" => Self::CopyUnmasked,
            "run-again-dead" => Self::RunAgainDead,
            "ask-agent-in-post-ai" => Self::AskAgentInPostAi,
            "ask-agent-not-sent" => Self::AskAgentNotSent,
            "card-keys-dead" => Self::CardKeysDead,
            "echo-off-taken" => Self::EchoOffTaken,
            "node-any-argv" => Self::NodeAnyArgv,
            "no-enter-recheck" => Self::NoEnterRecheck,
            "shared-history" => Self::SharedHistory,
            "strip-on-shell" => Self::StripOnShell,
            "bar-types-key" => Self::BarTypesKey,
            "postai-hook-bar" => Self::PostaiHookBar,
            "agent-strip-39" => Self::AgentStrip39,
            "agent-card-out-of-tab-order" => Self::AgentCardOutOfTabOrder,
            "approval-on-focus" => Self::ApprovalOnFocus,
            "card-steals-focus" => Self::CardStealsFocus,
            "always-allow-prefix-match" => Self::AlwaysAllowPrefixMatch,
            "postai-shows-agent-strip" => Self::PostaiShowsAgentStrip,
            "terminal-side-empty" => Self::TerminalSideEmpty,
            "agent-redraw-all-rows" => Self::AgentRedrawAllRows,
            "crash-keeps-card" => Self::CrashKeepsCard,
            "shift-enter-sends" => Self::ShiftEnterSends,
            "queued-prompt-sent-at-once" => Self::QueuedPromptSentAtOnce,
            "terminal-copy-wrong" => Self::TerminalCopyWrong,
            "tool-output-raw" => Self::ToolOutputRaw,
            "fallback-strip-39" => Self::FallbackStrip39,
            "start-in-new-pane" => Self::StartInNewPane,
            "alt-enter-same-pane" => Self::AltEnterSamePane,
            "shell-mode-starts-agent" => Self::ShellModeStartsAgent,
            "picker-unbound" => Self::PickerUnbound,
            "postai-agent-mode" => Self::PostaiAgentMode,
            "pending-not-needs-you" => Self::PendingNotNeedsYou,
            "turn-not-working" => Self::TurnNotWorking,
            "done-stays-unread" => Self::DoneStaysUnread,
            "crash-not-failed" => Self::CrashNotFailed,
            "status-agents-miscounted" => Self::StatusAgentsMiscounted,
            "status-needs-singular" => Self::StatusNeedsSingular,
            "status-agents-two-items" => Self::StatusAgentsTwoItems,
            "status-access-miscounted" => Self::StatusAccessMiscounted,
            "status-agents-in-post-ai" => Self::StatusAgentsInPostAi,
            "theme-name-wraps" => Self::ThemeNameWraps,
            "theme-name-no-ellipsis" => Self::ThemeNameNoEllipsis,
            "key-field-beside-text" => Self::KeyFieldBesideText,
            "prompt-no-placeholder" => Self::PromptNoPlaceholder,
            "prompt-box-fixed" => Self::PromptBoxFixed,
            "card-hide-button" => Self::CardHideButton,
            "changes-miscounted" => Self::ChangesMiscounted,
            "tools-agent-state-stale" => Self::ToolsAgentStateStale,
            "access-switch-noop" => Self::AccessSwitchNoop,
            "postai-tab-state" => Self::PostaiTabState,
            "agent-row-mode-swapped" => Self::AgentRowModeSwapped,
            "adapter-install-button" => Self::AdapterInstallButton,
            "acp-command-not-applied" => Self::AcpCommandNotApplied,
            "missing-font-kept" => Self::MissingFontKept,
            "acp-command-empty-kept" => Self::AcpCommandEmptyKept,
            "agent-field-out-of-tab-order" => Self::AgentFieldOutOfTabOrder,
            "postai-agent-tool-rows" => Self::PostaiAgentToolRows,
            "tab-slot-own-middle" => Self::TabSlotOwnMiddle,
            "tab-dot-shifts" => Self::TabDotShifts,
            "counts-ignore-setting" => Self::CountsIgnoreSetting,
            "pane-rows-always" => Self::PaneRowsAlways,
            "read-hidden-trees" => Self::ReadHiddenTrees,
            "read-every-change" => Self::ReadEveryChange,
            "no-watch" => Self::NoWatch,
            "blank-while-reading" => Self::BlankWhileReading,
            "redraw-unseen-change" => Self::RedrawUnseenChange,
            "tick-raw-look" => Self::TickRawLook,
            "editor-caret-off-row" => Self::EditorCaretOffRow,
            "imported-schemes-ignored" => Self::ImportedSchemesIgnored,
            "keyring-notice-chatgpt-only" => Self::KeyringNoticeChatgptOnly,
            "preview-panel-sticky" => Self::PreviewPanelSticky,
            "all-mode-shows-move" => Self::AllModeShowsMove,
            "old-server-move-enabled" => Self::OldServerMoveEnabled,
            "reopen-all-ignored" => Self::ReopenAllIgnored,
            "relink-per-pane" => Self::RelinkPerPane,
            "running-command-at-shell" => Self::RunningCommandAtShell,
            "help-model-wraps" => Self::HelpModelWraps,
            "no-focus-in-out" => Self::NoFocusInOut,
            "system-theme-always-dark" => Self::SystemThemeAlwaysDark,
            "editor-menu-lsp-enabled" => Self::EditorMenuLspEnabled,
            "editor-menu-keeps-cursor" => Self::EditorMenuKeepsCursor,
            "editor-menu-item-misfires" => Self::EditorMenuItemMisfires,
            "editor-menu-esc-keeps-open" => Self::EditorMenuEscKeepsOpen,
            "server-card-name-hidden" => Self::ServerCardNameHidden,
            "side-folder-full-path" => Self::SideFolderFullPath,
            "watch-hops-to-window" => Self::WatchHopsToWindow,
            "keys-no-rename-row" => Self::KeysNoRenameRow,
            "disabled-label-full-ink" => Self::DisabledLabelFullInk,
            "client-no-close-watch" => Self::ClientNoCloseWatch,
            "input-cleared-on-failed-send" => Self::InputClearedOnFailedSend,
            "gap-keys-dropped" => Self::GapKeysDropped,
            "gap-keys-twice" => Self::GapKeysTwice,
            "window-reconnect-unnamed" => Self::WindowReconnectUnnamed,
            "closed-dialog-hit-mismatch" => Self::ClosedDialogHitMismatch,
            "emptied-window-stays" => Self::EmptiedWindowStays,
            "drag-drop-ignored" => Self::DragDropIgnored,
            "drop-on-nothing-ignored" => Self::DropOnNothingIgnored,
            "place-ignored" => Self::PlaceIgnored,
            "placed-folder-hidden" => Self::PlacedFolderHidden,
            "drag-cancel-tears-off" => Self::DragCancelTearsOff,
            "drag-cancel-still-moves" => Self::DragCancelStillMoves,
            "drag-accepts-other-instance" => Self::DragAcceptsOtherInstance,
            "drag-last-tab-keeps-closed" => Self::DragLastTabKeepsClosed,
            "drop-refusal-unreported" => Self::DropRefusalUnreported,
            "signal-keeps-window-open" => Self::SignalKeepsWindowOpen,
            "restored-window-not-reclaimed" => Self::RestoredWindowNotReclaimed,
            "end-shells-wrong-focus" => Self::EndShellsWrongFocus,
            "end-shells-not-danger" => Self::EndShellsNotDanger,
            "folds-shared-across-windows" => Self::FoldsSharedAcrossWindows,
            "numbers-global" => Self::NumbersGlobal,
            "switcher-misses-other-windows" => Self::SwitcherMissesOtherWindows,
            "light-window-not-greyed" => Self::LightWindowNotGreyed,
            "light-shows-ai-card" => Self::LightShowsAiCard,
            "palette-restart-resets" => Self::PaletteRestartResets,
            "new-window-drops-instance" => Self::NewWindowDropsInstance,
            "window-opens-in-pane" => Self::WindowOpensInPane,
            "window-view-all" => Self::WindowViewAll,
            "status-global-revision" => Self::StatusGlobalRevision,
            "side-tabs-uncached" => Self::SideTabsUncached,
            "side-cache-key-misses-state" => Self::SideCacheKeyMissesState,
            "top-tabs-uncached" => Self::TopTabsUncached,
            "tab-key-misses-state" => Self::TabKeyMissesState,
            "closed-window-ends-shells" => Self::ClosedWindowEndsShells,
            "servers-page-missing" => Self::ServersPageMissing,
            "servers-wrong-card-order" => Self::ServersWrongCardOrder,
            "remove-enabled-with-panes" => Self::RemoveEnabledWithPanes,
            "add-dialog-accepts-bad-name" => Self::AddDialogAcceptsBadName,
            "servers-control-wrong-height" => Self::ServersControlWrongHeight,
            "profile-dialog-missing" => Self::ProfileDialogMissing,
            "reset-without-ask" => Self::ResetWithoutAsk,
            "servers-restart-asks-or-ends" => Self::ServersRestartAsksOrEnds,
            "servers-reset-wipes-list" => Self::ServersResetWipesList,
            "light-cursor-pointer" => Self::LightCursorPointer,
            "remote-light-not-greyed" => Self::RemoteLightNotGreyed,
            "files-hold-the-look" => Self::FilesHoldTheLook,
            "ignored-children-plain" => Self::IgnoredChildrenPlain,
            "broken-keeps-old-count" => Self::BrokenKeepsOldCount,
            "status-no-changes" => Self::StatusNoChanges,
            "count-cut" => Self::CountCut,
            "list-not-following-focus" => Self::ListNotFollowingFocus,
            "band-enter-reverts" => Self::BandEnterReverts,
            "revert-writes-disk" => Self::RevertWritesDisk,
            "raw-file-names" => Self::RawFileNames,
            "read-on-draw-thread" => Self::ReadOnDrawThread,
            "rename-on-cross-click" => Self::RenameOnCrossClick,
            "field-keys-to-pane" => Self::FieldKeysToPane,
            "osc-overwrites-name" => Self::OscOverwritesName,
            "second-line-branch" => Self::SecondLineBranch,
            "window-title-auto" => Self::WindowTitleAuto,
            "name-window-only" => Self::NameWindowOnly,
            "rename-names-panes" => Self::RenameNamesPanes,
            "cursor-arrow-on-controls" => Self::CursorArrowOnControls,
            "field-pointer" => Self::FieldPointer,
            "disabled-keeps-cursor" => Self::DisabledKeepsCursor,
            "mouse-mode-ibeam" => Self::MouseModeIbeam,
            "tab-drag-arrow" => Self::TabDragArrow,
            "divider-arrow" => Self::DividerArrow,
            "ask-segment-missing" => Self::AskSegmentMissing,
            "ask-runs-command" => Self::AskRunsCommand,
            "ask-esc-loses-question" => Self::AskEscLosesQuestion,
            "ask-esc-keeps-stream" => Self::AskEscKeepsStream,
            "ask-error-clears-question" => Self::AskErrorClearsQuestion,
            "coding-starts-agent" => Self::CodingStartsAgent,
            "ask-puts-prose" => Self::AskPutsProse,
            "ask-chip-out-of-tab-order" => Self::AskChipOutOfTabOrder,
            "postai-ask-segment" => Self::PostaiAskSegment,
            "input-scrolls-command" => Self::InputScrollsCommand,
            "postai-calls-model" => Self::PostaiCallsModel,
            "panel-runs-card" => Self::PanelRunsCard,
            "help-panel-260" => Self::HelpPanel260,
            "panel-window-wide" => Self::PanelWindowWide,
            "helpwin-no-button" => Self::HelpwinNoButton,
            "helpwin-stays-docked" => Self::HelpwinStaysDocked,
            "helpwin-new-thread" => Self::HelpwinNewThread,
            "helpwin-put-lost" => Self::HelpwinPutLost,
            "helpwin-not-following" => Self::HelpwinNotFollowing,
            "helpwin-hotkey-docks" => Self::HelpwinHotkeyDocks,
            "helpwin-putback-loses" => Self::HelpwinPutbackLoses,
            "helpwin-close-clears" => Self::HelpwinCloseClears,
            "helpwin-survives-postai" => Self::HelpwinSurvivesPostai,
            "helpwin-remote-opens" => Self::HelpwinRemoteOpens,
            "helpwin-own-theme" => Self::HelpwinOwnTheme,
            "helpwin-square-corners" => Self::HelpwinSquareCorners,
            "helpwin-size-forgotten" => Self::HelpwinSizeForgotten,
            "project-files-stay" => Self::ProjectFilesStay,
            "project-unsaved-lost" => Self::ProjectUnsavedLost,
            "project-undo-many" => Self::ProjectUndoMany,
            "project-moves-before-files" => Self::ProjectMovesBeforeFiles,
            "project-join-apart" => Self::ProjectJoinApart,
            "project-not-followed" => Self::ProjectNotFollowed,
            "project-other-moves" => Self::ProjectOtherMoves,
            "project-timeout-ignored" => Self::ProjectTimeoutIgnored,
            "project-unfolds" => Self::ProjectUnfolds,
            "project-drafts-lost" => Self::ProjectDraftsLost,
            "project-cancel-loses-files" => Self::ProjectCancelLosesFiles,
            "project-on-old-server" => Self::ProjectOnOldServer,
            "frame-ignores-desktop" => Self::FrameIgnoresDesktop,
            "frame-over-framed" => Self::FrameOverFramed,
            "frame-under-dialogs" => Self::FrameUnderDialogs,
            "helpwin-redraws" => Self::HelpwinRedraws,
            "helpwin-redraws-with-main" => Self::HelpwinRedrawsWithMain,
            "side-shell-missing" => Self::SideShellMissing,
            "side-shell-steals-split" => Self::SideShellStealsSplit,
            "side-shell-runs-in-agent" => Self::SideShellRunsInAgent,
            "side-shell-fold-broken" => Self::SideShellFoldBroken,
            "side-shell-sigint-hits-agent" => Self::SideShellSigintHitsAgent,
            "side-shell-hide-kills" => Self::SideShellHideKills,
            "side-shell-password-leaks" => Self::SideShellPasswordLeaks,
            "side-shell-paste-answers" => Self::SideShellPasteAnswers,
            "side-shell-log-on-by-default" => Self::SideShellLogOnByDefault,
            "side-shell-log-unmasked" => Self::SideShellLogUnmasked,
            "side-shell-visible-to-agent-api" => Self::SideShellVisibleToAgentApi,
            "side-shell-send-presses-enter" => Self::SideShellSendPressesEnter,
            "side-shell-send-unmasked" => Self::SideShellSendUnmasked,
            "side-shell-send-during-question" => Self::SideShellSendDuringQuestion,
            "side-shell-auto-cd" => Self::SideShellAutoCd,
            "side-shell-closes-on-agent-exit" => Self::SideShellClosesOnAgentExit,
            "side-shell-acp-submits" => Self::SideShellAcpSubmits,
            "side-shell-agent-only" => Self::SideShellAgentOnly,
            "side-shell-paste-presses-enter" => Self::SideShellPastePressesEnter,
            "side-shell-label-says-agent" => Self::SideShellLabelSaysAgent,
            "side-shell-opens-at-prompt" => Self::SideShellOpensAtPrompt,
            "helpwin-ignores-animations" => Self::HelpwinIgnoresAnimations,
            "help-run-button" => Self::HelpRunButton,
            "put-in-input-runs" => Self::PutInInputRuns,
            "sent-line-missing" => Self::SentLineMissing,
            "ask-about-unattached" => Self::AskAboutUnattached,
            "ask-about-failed-only" => Self::AskAboutFailedOnly,
            "help-raw-control-bytes" => Self::HelpRawControlBytes,
            "help-fence-lines" => Self::HelpFenceLines,
            "cards-after-prose" => Self::CardsAfterProse,
            "stop-key-unbound" => Self::StopKeyUnbound,
            "stop-local-only" => Self::StopLocalOnly,
            "stop-after-side-filter" => Self::StopAfterSideFilter,
            "stop-after-settings" => Self::StopAfterSettings,
            "stop-after-popover" => Self::StopAfterPopover,
            "stop-after-palette" => Self::StopAfterPalette,
            "stop-after-about" => Self::StopAfterAbout,
            "stop-after-open-file" => Self::StopAfterOpenFile,
            "stop-after-first-start" => Self::StopAfterFirstStart,
            "palette-stop-noop" => Self::PaletteStopNoop,
            "stop-kills-commands" => Self::StopKillsCommands,
            "toggle-all-panes" => Self::ToggleAllPanes,
            "toggle-first-pane" => Self::ToggleFirstPane,
            "palette-access-noop" => Self::PaletteAccessNoop,
            "toggle-refused-after-stop" => Self::ToggleRefusedAfterStop,
            "stop-stale-switches" => Self::StopStaleSwitches,
            "stop-no-notice" => Self::StopNoNotice,
            "resume-noop" => Self::ResumeNoop,
            "help-card-out-of-tab-order" => Self::HelpCardOutOfTabOrder,
            "postai-shows-help" => Self::PostaiShowsHelp,
            "no-glyph-fallback" => Self::NoGlyphFallback,
            "fallback-unscaled" => Self::FallbackUnscaled,
            "fallback-as-primary" => Self::FallbackAsPrimary,
            "default-uses-fontconfig" => Self::DefaultUsesFontconfig,
            "missing-font-no-fallback" => Self::MissingFontNoFallback,
            "bundled-symbols-dropped" => Self::BundledSymbolsDropped,
            "hunk-band-missing" => Self::HunkBandMissing,
            "review-not-offered" => Self::ReviewNotOffered,
            "enter-in-text-accepts" => Self::EnterInTextAccepts,
            "reject-writes-disk" => Self::RejectWritesDisk,
            "stale-accepts" => Self::StaleAccepts,
            "postai-review" => Self::PostaiReview,
            "no-reload" => Self::NoReload,
            "save-over-conflict" => Self::SaveOverConflict,
            "settings-row-lies" => Self::SettingsRowLies,
            "coding-font-dropped" => Self::CodingFontDropped,
            "ligatures-always" => Self::LigaturesAlways,
            "ligatures-never" => Self::LigaturesNever,
            "ligature-cursor-cluster" => Self::LigatureCursorCluster,
            "ligature-selection-cluster" => Self::LigatureSelectionCluster,
            "ligatures-default-on" => Self::LigaturesDefaultOn,
            "revert-whole-file" => Self::RevertWholeFile,
            "git-ticks-missing" => Self::GitTicksMissing,
            "fit-primary-glyphs" => Self::FitPrimaryGlyphs,
            "load-all-fonts" => Self::LoadAllFonts,
            "lazy-font-not-loaded" => Self::LazyFontNotLoaded,
            "title-icon-missing" => Self::TitleIconMissing,
            "icon-from-master" => Self::IconFromMaster,
            "app-menu-dead" => Self::AppMenuDead,
            "palette-no-about" => Self::PaletteNoAbout,
            "about-version-stale" => Self::AboutVersionStale,
            "about-logo-missing" => Self::AboutLogoMissing,
            "about-raw-colours" => Self::AboutRawColours,
            "about-esc-dead" => Self::AboutEscDead,
            "about-credit-missing" => Self::AboutCreditMissing,
            "about-copyright-missing" => Self::AboutCopyrightMissing,
            "about-maker-missing" => Self::AboutMakerMissing,
            "logo-every-start" => Self::LogoEveryStart,
            "logo-setting-ignored" => Self::LogoSettingIgnored,
            "logo-reads-key" => Self::LogoReadsKey,
            "logo-no-then" => Self::LogoNoThen,
            "connect-shortcut" => Self::ConnectShortcut,
            "picker-pattern-hosts" => Self::PickerPatternHosts,
            "picker-passes-option" => Self::PickerPassesOption,
            "connect-in-place" => Self::ConnectInPlace,
            "no-host-line" => Self::NoHostLine,
            "top-tabs-no-host" => Self::TopTabsNoHost,
            "files-on-remote" => Self::FilesOnRemote,
            "answer-shown" => Self::AnswerShown,
            "cancel-leaves-ssh" => Self::CancelLeavesSsh,
            "lost-not-dimmed" => Self::LostNotDimmed,
            "keys-kept-while-down" => Self::KeysKeptWhileDown,
            "retry-every-second" => Self::RetryEverySecond,
            "back-not-undimmed" => Self::BackNotUndimmed,
            "restart-said-same" => Self::RestartSaidSame,
            "retry-asks" => Self::RetryAsks,
            "close-asks" => Self::CloseAsks,
            "disconnect-stops-server" => Self::DisconnectStopsServer,
            "stop-default-stop" => Self::StopDefaultStop,
            "missing-said-generic" => Self::MissingSaidGeneric,
            "install-old-commands" => Self::InstallOldCommands,
            "local-reads" => Self::LocalReads,
            "session-ignored" => Self::SessionIgnored,
            "newer-talks" => Self::NewerTalks,
            "older-not-said" => Self::OlderNotSaid,
            "logo-always-colour" => Self::LogoAlwaysColour,
            "logo-ignores-animations" => Self::LogoIgnoresAnimations,
            "logo-appearance-ignored" => Self::LogoAppearanceIgnored,
            "logo-first-sent-to-old-server" => Self::LogoFirstSentToOldServer,
            "logo-wrong-art" => Self::LogoWrongArt,
            "logo-picks-40" => Self::LogoPicks40,
            "logo-colours-swapped" => Self::LogoColoursSwapped,
            "logo-never-stops" => Self::LogoNeverStops,
            "logo-cursor-left-hidden" => Self::LogoCursorLeftHidden,
            "logo-every-tab" => Self::LogoEveryTab,
            "logo-reset-writes-default" => Self::LogoResetWritesDefault,
            "build-notice-off" => Self::BuildNoticeOff,
            "no-focus-report" => Self::NoFocusReport,
            "reset-keeps-value" => Self::ResetKeepsValue,
            "reset-shown-at-default" => Self::ResetShownAtDefault,
            "page-reset-clears-models" => Self::PageResetClearsModels,
            // The reset gate's names for the same faults (scripts/settings/gate_settings_reset.py).
            "reset-always" => Self::ResetShownAtDefault,
            "reset-writes-old" => Self::ResetKeepsValue,
            "reset-page-user-data" => Self::PageResetClearsModels,
            "reset-page-all" => Self::ResetPageAll,
            "default-twice" => Self::DefaultTwice,
            "row-reset-whole-list" => Self::RowResetWholeList,
            "disabled-full-opacity" => Self::DisabledFullOpacity,
            "label-low" => Self::LabelLow,
            "slow-paint" => Self::SlowPaint,
            "ai-features-old-label" => Self::AiFeaturesOldLabel,
            "ai-features-inverted" => Self::AiFeaturesInverted,
            "stale-look-followed" => Self::StaleLookFollowed,
            "plus-opens-dialog" => Self::PlusOpensDialog,
            "disabled-still-opens" => Self::DisabledStillOpens,
            "ai-off-offers-agents" => Self::AiOffOffersAgents,
            "shown-differs-from-run" => Self::ShownDiffersFromRun,
            "mockup-name-rule" => Self::MockupNameRule,
            "list-runs-git-status" => Self::ListRunsGitStatus,
            "dialog-runs-add" => Self::DialogRunsAdd,
            "boltty-runs-worktree-add" => Self::BolttyRunsWorktreeAdd,
            "unquoted-branch" => Self::UnquotedBranch,
            "unquoted-repo" => Self::UnquotedRepo,
            "posix-quoting-in-fish" => Self::PosixQuotingInFish,
            "task-controls-kept" => Self::TaskControlsKept,
            "dash-task-accepted" => Self::DashTaskAccepted,
            "bidi-raw" => Self::BidiRaw,
            "agent-starts-anyway" => Self::AgentStartsAnyway,
            "reuses-empty-folder" => Self::ReusesEmptyFolder,
            "folder-checked-once" => Self::FolderCheckedOnce,
            "dialog-opens-unfocused" => Self::DialogOpensUnfocused,
            "dialog-wrapper-outline" => Self::DialogWrapperOutline,
            "tab-keeps-typing" => Self::TabKeepsTyping,
            "space-not-a-chord" => Self::SpaceNotAChord,
            "card-lets-mouse-through" => Self::CardLetsMouseThrough,
            "field-drops-space" => Self::FieldDropsSpace,
            "field-click-drops-keys" => Self::FieldClickDropsKeys,
            "secret-copies" => Self::SecretCopies,
            "rename-ends-on-drag-out" => Self::RenameEndsOnDragOut,
            "split-ignored" => Self::SplitIgnored,
            "template-ignored" => Self::TemplateIgnored,
            "outside-process-ignored" => Self::OutsideProcessIgnored,
            "held-clickable" => Self::HeldClickable,
            "enter-removes" => Self::EnterRemoves,
            "remove-forces" => Self::RemoveForces,
            "remove-deletes-branch" => Self::RemoveDeletesBranch,
            "boltty-runs-remove" => Self::BolttyRunsRemove,
            "unquoted-remove" => Self::UnquotedRemove,
            "stale-ignored-list" => Self::StaleIgnoredList,
            "list-remembered" => Self::ListRemembered,
            "close-removes-worktree" => Self::CloseRemovesWorktree,
            "task-quote-posix-only" => Self::TaskQuotePosixOnly,
            "task-quote-env-shell" => Self::TaskQuoteEnvShell,
            "task-quote-unknown-as-posix" => Self::TaskQuoteUnknownAsPosix,
            "task-dash-typed" => Self::TaskDashTyped,
            "task-controls-typed" => Self::TaskControlsTyped,
            "task-typed-before-prompt" => Self::TaskTypedBeforePrompt,
            "agent-text-to-program" => Self::AgentTextToProgram,
            "history-enter-runs" => Self::HistoryEnterRuns,
            "history-ignores-binding" => Self::HistoryIgnoresBinding,
            "history-handover-enter" => Self::HistoryHandoverEnter,
            "history-grabs-programs" => Self::HistoryGrabsPrograms,
            "history-lists-secrets" => Self::HistoryListsSecrets,
            "history-hides-by-stars" => Self::HistoryHidesByStars,
            "history-shows-agents" => Self::HistoryShowsAgents,
            "history-starts-in-repository" => Self::HistoryStartsInRepository,
            "history-ranks-matches" => Self::HistoryRanksMatches,
            "history-counts-twice" => Self::HistoryCountsTwice,
            "history-reads-on-draw-thread" => Self::HistoryReadsOnDrawThread,
            "history-presses-keys" => Self::HistoryPressesKeys,
            "history-delete-leaves-text" => Self::HistoryDeleteLeavesText,
            "history-delete-one-run" => Self::HistoryDeleteOneRun,
            "history-buttons-dead" => Self::HistoryButtonsDead,
            "history-server-ignored" => Self::HistoryServerIgnored,
            "history-server-unmarked" => Self::HistoryServerUnmarked,
            "history-server-always" => Self::HistoryServerAlways,
            "history-server-delete-silent" => Self::HistoryServerDeleteSilent,
            "recall-saved-ignored" => Self::RecallSavedIgnored,
            "recall-saved-first" => Self::RecallSavedFirst,
            "recall-repeats" => Self::RecallRepeats,
            "recall-offers-masked" => Self::RecallOffersMasked,
            "recall-offers-agents" => Self::RecallOffersAgents,
            "recall-remote-local-file" => Self::RecallRemoteLocalFile,
            "recall-reads-on-key" => Self::RecallReadsOnKey,
            "recall-keeps-deleted" => Self::RecallKeepsDeleted,
            "recall-live-walk" => Self::RecallLiveWalk,
            "question-counts-window" => Self::QuestionCountsWindow,
            "remote-history-local-list" => Self::RemoteHistoryLocalList,
            "remote-history-local-delete" => Self::RemoteHistoryLocalDelete,
            "remote-history-old-silent" => Self::RemoteHistoryOldSilent,
            "remote-history-lost-silent" => Self::RemoteHistoryLostSilent,
            "remote-history-lost-local" => Self::RemoteHistoryLostLocal,
            "remote-history-local-repository" => Self::RemoteHistoryLocalRepository,
            "remote-history-endless" => Self::RemoteHistoryEndless,
            "remote-history-reads-on" => Self::RemoteHistoryReadsOn,
            "remote-tab-asks-local-shell" => Self::RemoteTabAsksLocalShell,
            "remote-home-local" => Self::RemoteHomeLocal,
            "remote-projects-on-this-disk" => Self::RemoteProjectsOnThisDisk,
            "program-notice-markup" => Self::ProgramNoticeMarkup,
            "tab-uses-reported-folder" => Self::TabUsesReportedFolder,
            "tab-uses-titled-shell" => Self::TabUsesTitledShell,
            "card-skipped" => Self::CardSkipped,
            "card-auto-choice" => Self::CardAutoChoice,
            "card-not-modal" => Self::CardNotModal,
            "card-not-saved" => Self::CardNotSaved,
            "esc-turns-off" => Self::EscTurnsOff,
            "no-answer-turns-off" => Self::NoAnswerTurnsOff,
            "reset-keeps-off" => Self::ResetKeepsOff,
            "card-raw-colours" => Self::CardRawColours,
            "folded-project-hidden" => Self::FoldedProjectHidden,
            "header-switches-project" => Self::HeaderSwitchesProject,
            "refold-on-switch" => Self::RefoldOnSwitch,
            "folded-hides-waiting" => Self::FoldedHidesWaiting,
            "pane-row-click-dead" => Self::PaneRowClickDead,
            "pane-rows-single" => Self::PaneRowsSingle,
            "filter-current-project" => Self::FilterCurrentProject,
            "numbers-skip-folded" => Self::NumbersSkipFolded,
            "l-in-terminal" => Self::LInTerminal,
            "picker-no-write" => Self::PickerNoWrite,
            "switcher-in-list-order" => Self::SwitcherInListOrder,
            "switch-before-release" => Self::SwitchBeforeRelease,
            "lines-wrong-level-colour" => Self::LinesWrongLevelColour,
            "guide-off-half-pixel" => Self::GuideOffHalfPixel,
            "turn-radius-4" => Self::TurnRadius4,
            "lines-full-opacity" => Self::LinesFullOpacity,
            "trace-route-missing" => Self::TraceRouteMissing,
            "cards-draw-lines" => Self::CardsDrawLines,
            "off-draws-lines" => Self::OffDrawsLines,
            "folds-forgotten-on-restart" => Self::FoldsForgottenOnRestart,
            "ai-setting-not-written" => Self::AiSettingNotWritten,
            "key-field-records-text" => Self::KeyFieldRecordsText,
            "test-connection-no-list" => Self::TestConnectionNoList,
            "postai-ai-page" => Self::PostaiAiPage,
            "timeout-ignores-config" => Self::TimeoutIgnoresConfig,
            "greeting-row-kept" => Self::GreetingRowKept,
            "paint-row-kept" => Self::PaintRowKept,
            "folds-moved" => Self::FoldsMoved,
            "marker-written" => Self::MarkerWritten,
            "agent-add-not-written" => Self::AgentAddNotWritten,
            "agent-remove-wrong-row" => Self::AgentRemoveWrongRow,
            "agent-add-drops-acp" => Self::AgentAddDropsAcp,
            "agent-blank-written" => Self::AgentBlankWritten,
            "agent-rows-capped-16" => Self::AgentRowsCapped16,
            "restore-row-not-written" => Self::RestoreRowNotWritten,
            "restore-agents-row-not-written" => Self::RestoreAgentsRowNotWritten,
            "program-toggle-not-written" => Self::ProgramToggleNotWritten,
            "greyed-program-added" => Self::GreyedProgramAdded,
            "fill-over-text" => Self::FillOverText,
            "fill-writes-both" => Self::FillWritesBoth,
            "fill-starts-agent" => Self::FillStartsAgent,
            "restore-layout-in-general" => Self::RestoreLayoutInGeneral,
            "kept-rows-ungrouped" => Self::KeptRowsUngrouped,
            "kept-rows-not-written" => Self::KeptRowsNotWritten,
            "kept-rows-take-any" => Self::KeptRowsTakeAny,
            "page-reset-clears-agents" => Self::PageResetClearsAgents,
            "terminal-colour-not-written" => Self::TerminalColourNotWritten,
            "reset-removes-all-colours" => Self::ResetRemovesAllColours,
            "selection-shows-blend" => Self::SelectionShowsBlend,
            "bad-colour-written" => Self::BadColourWritten,
            "line-programs-bad-written" => Self::LineProgramsBadWritten,
            "line-programs-not-followed" => Self::LineProgramsNotFollowed,
            "line-programs-empty-kept" => Self::LineProgramsEmptyKept,
            "scheme-colour-keeps-mark" => Self::SchemeColourKeepsMark,
            "page-reset-keeps-terminal-colors" => Self::PageResetKeepsTerminalColors,
            "ansi-write-zeroes-others" => Self::AnsiWriteZeroesOthers,
            "tools-written-in-click-order" => Self::ToolsWrittenInClickOrder,
            "tools-default-kept" => Self::ToolsDefaultKept,
            "omarchy-terminal-pick-leaves" => Self::OmarchyTerminalPickLeaves,
            "omarchy-window-pick-leaves" => Self::OmarchyWindowPickLeaves,
            "omarchy-reset-leaves" => Self::OmarchyResetLeaves,
            "page-reset-keeps-window-colors" => Self::PageResetKeepsWindowColors,
            "omarchy-row-reset-leaves" => Self::OmarchyRowResetLeaves,
            "omarchy-row-reset-everywhere" => Self::OmarchyRowResetEverywhere,
            "omarchy-row-reset-drops-cards" => Self::OmarchyRowResetDropsCards,
            "omarchy-row-reset-shown-following" => Self::OmarchyRowResetShownFollowing,
            "window-no-reconnect" => Self::WindowNoReconnect,
            "escape-leaves-popup" => Self::EscapeLeavesPopup,
            "editor-popup-keeps-keyboard" => Self::EditorPopupKeepsKeyboard,
            "editor-size-waits" => Self::EditorSizeWaits,
            "bars-ignore-folds" => Self::BarsIgnoreFolds,
            "fold-popup-counts-lines" => Self::FoldPopupCountsLines,
            "config-problem-silent" => Self::ConfigProblemSilent,
            // The session server plants it: the window only takes the name.
            "open-state-folder-unsaid" => Self::OpenStateFolderUnsaid,
            "open-settings-folder-unsaid" => Self::OpenSettingsFolderUnsaid,
            "private-group-said" => Self::PrivateGroupSaid,
            "build-line-stays" => Self::BuildLineStays,
            "handles-uncounted" => Self::HandlesUncounted,
            "completion-asked-once" => Self::CompletionAskedOnce,
            "gap-notice-stays" => Self::GapNoticeStays,
            "lost-stays-lost" => Self::LostStaysLost,
            "fake-release-counts" => Self::FakeReleaseCounts,
            "exit-loses-editor" => Self::ExitLosesEditor,
            "field-leaks-to-pane" => Self::FieldLeaksToPane,
            "field-caret-off-screen" => Self::FieldCaretOffScreen,
            "field-cursor-arrow" => Self::FieldCursorArrow,
            "field-keeps-old-caret" => Self::FieldKeepsOldCaret,
            "whole-text-lost" => Self::WholeTextLost,
            "pane-link-stays-lost" => Self::PaneLinkStaysLost,
            "palette-no-ask" => Self::PaletteNoAsk,
            // Moving tabs and projects in the side tabs (side_drag.rs).
            "drag-crosses-projects" => Self::DragCrossesProjects,
            "drag-esc-ignored" => Self::DragEscIgnored,
            "drop-line-off-by-one" => Self::DropLineOffByOne,
            "order-not-kept" => Self::OrderNotKept,
            "header-drops-inside" => Self::HeaderDropsInside,
            "folds-lost-on-move" => Self::FoldsLostOnMove,
            "key-crosses-projects" => Self::KeyCrossesProjects,
            "empty-project-shown" => Self::EmptyProjectShown,
            "focus-loss-ignored" => Self::FocusLossIgnored,
            "drag-shows-tab" => Self::DragShowsTab,
            "other-draggable" => Self::OtherDraggable,
            "filter-ignored" => Self::FilterIgnored,
            "pane-key-to-program" => Self::PaneKeyToProgram,
            "top-tabs-key-eaten" => Self::TopTabsKeyEaten,
            "no-edge-scroll" => Self::NoEdgeScroll,
            "card-takes-keys" => Self::CardTakesKeys,
            "keep-not-written" => Self::KeepNotWritten,
            "settings-no-confirm" => Self::SettingsNoConfirm,
            // The finish of the agent view and the editor.
            "tool-rows-boxed" => Self::ToolRowsBoxed,
            "message-field-double-ring" => Self::MessageFieldDoubleRing,
            "message-field-with-compose" => Self::MessageFieldWithCompose,
            "compose-taller-than-switcher" => Self::ComposeTallerThanSwitcher,
            "change-colours-plain" => Self::ChangeColoursPlain,
            "review-text-mid-word" => Self::ReviewTextMidWord,
            "review-position-never-shrinks" => Self::ReviewPositionNeverShrinks,
            "review-text-cut-first" => Self::ReviewTextCutFirst,
            "review-position-no-tooltip" => Self::ReviewPositionNoTooltip,
            "review-buttons-lose-labels" => Self::ReviewButtonsLoseLabels,
            "editor-tab-pill-border" => Self::EditorTabPillBorder,
            "duration-bare" => Self::DurationBare,
            "close-waits-for-links" => Self::CloseWaitsForLinks,
            "slow-tree-no-wait" => Self::SlowTreeNoWait,
            "reads-on-workers" => Self::ReadsOnWorkers,
            "counts-switch-unseen" => Self::CountsSwitchUnseen,
            "corner-step-unseen" => Self::CornerStepUnseen,
            "side-close-remembers" => Self::SideCloseRemembers,
            "totals-every-frame" => Self::TotalsEveryFrame,
            "open-files-default" => Self::OpenFilesDefault,
            "plates-shared" => Self::PlatesShared,
            "side-row-key-shared" => Self::SideRowKeyShared,
            "side-pointer-in-key" => Self::SidePointerInKey,
            "side-key-every-frame" => Self::SideKeyEveryFrame,
            "badge-frozen" => Self::BadgeFrozen,
            _ => Self::None,
        }
    }

    #[cfg(feature = "control-faults")]
    pub(crate) fn from_environment() -> Self {
        std::env::var(FAULT_VARIABLE)
            .map_or_else(|_| Self::default(), |name| Self::from_name(&name))
    }

    #[cfg(not(feature = "control-faults"))]
    pub(crate) fn from_environment() -> Self {
        Self::default()
    }

    /// A window whose session server went away never connects to the next one.
    pub fn window_no_reconnect(self) -> bool {
        self == Self::WindowNoReconnect
    }

    /// The window's Restart session server and Stop session server act at once, without asking.
    pub fn palette_no_ask(self) -> bool {
        self == Self::PaletteNoAsk
    }

    /// A hit box 4 device pixels larger than the painted box on every side.
    pub fn hit_larger(self) -> bool {
        self == Self::HitLarger
    }

    /// A control that fires on press instead of on release.
    pub fn press_fires(self) -> bool {
        self == Self::PressFires
    }

    /// Whether the control at this place in the Tab order is left out of it (the third one).
    pub fn tab_skip(self, index: usize) -> bool {
        self == Self::TabSkip && index == 2
    }

    /// A focus border drawn two device pixels wide.
    pub fn border_two_pixels(self) -> bool {
        self == Self::BorderTwoPixels
    }

    /// A popover placed on its opener's top-left corner, covering it.
    pub fn popover_over_opener(self) -> bool {
        self == Self::PopoverOverOpener
    }

    /// Esc closes a popover without giving the focus back to what had it.
    pub fn esc_loses_focus(self) -> bool {
        self == Self::EscLosesFocus
    }

    /// The palette leaves out its last row, the offer to run what was typed in the pane.
    pub fn palette_no_run(self) -> bool {
        self == Self::PaletteNoRun
    }

    /// Ctrl+S in an editor pane that writes nothing to the file.
    pub fn save_not_written(self) -> bool {
        self == Self::SaveNotWritten
    }

    /// An editor pane's pending-change marker that stays once it has shown, after a save too.
    pub fn marker_stays(self) -> bool {
        self == Self::MarkerStays
    }

    /// Editor keywords drawn one ANSI colour along from the theme's (ANSI 6 instead of 5).
    pub fn syntax_off_by_one(self) -> bool {
        self == Self::SyntaxOffByOne
    }

    /// An editor pane that closes with its pending changes, which are lost.
    /// The editor pane's planted fault `gutter-short`.
    pub fn gutter_short(self) -> bool {
        self == Self::GutterShort
    }

    /// The editor pane's planted fault `editor-full-relayout`.
    pub fn editor_full_relayout(self) -> bool {
        self == Self::EditorFullRelayout
    }

    /// The editor pane's planted fault `escapes-raw`.
    pub fn escapes_raw(self) -> bool {
        self == Self::EscapesRaw
    }

    /// The editor pane's planted fault `ime-stub`.
    pub fn ime_stub(self) -> bool {
        self == Self::ImeStub
    }

    /// The editor pane's planted fault `blink-redraws-all`.
    pub fn blink_redraws_all(self) -> bool {
        self == Self::BlinkRedrawsAll
    }

    /// The editor pane's language server fault `completion-unfiltered`.
    pub fn completion_unfiltered(self) -> bool {
        self == Self::CompletionUnfiltered
    }

    /// The editor pane's language server fault `hover-raw-markdown`.
    pub fn hover_raw_markdown(self) -> bool {
        self == Self::HoverRawMarkdown
    }

    /// The editor pane's language server fault `diag-off-by-one`.
    pub fn diag_off_by_one(self) -> bool {
        self == Self::DiagOffByOne
    }

    /// The editor pane's language server fault `rename-writes-disk`.
    pub fn rename_writes_disk(self) -> bool {
        self == Self::RenameWritesDisk
    }

    /// The editor pane's language server fault `missing-silent`.
    pub fn missing_silent(self) -> bool {
        self == Self::MissingSilent
    }

    /// The editor pane's language server fault `notice-every-file`.
    pub fn notice_every_file(self) -> bool {
        self == Self::NoticeEveryFile
    }

    /// The editor pane's language server fault `crash-blocks`.
    pub fn crash_blocks(self) -> bool {
        self == Self::CrashBlocks
    }

    /// The editor pane's language server fault `slow-blocks`.
    pub fn slow_blocks(self) -> bool {
        self == Self::SlowBlocks
    }

    /// The editor pane's language server fault `format-waits-forever`.
    pub fn format_waits_forever(self) -> bool {
        self == Self::FormatWaitsForever
    }

    /// The editor pane's language server fault `definition-peeks`.
    pub fn definition_peeks(self) -> bool {
        self == Self::DefinitionPeeks
    }

    /// The editor pane's language server fault `problems-stale`.
    pub fn problems_stale(self) -> bool {
        self == Self::ProblemsStale
    }

    /// The editor pane's language server fault `quickfix-runs-local`.
    pub fn quickfix_runs_local(self) -> bool {
        self == Self::QuickfixRunsLocal
    }

    /// The editor's planted fault `limit-not-live`: a changed colour limit waits for the next start.
    pub fn limit_not_live(self) -> bool {
        self == Self::LimitNotLive
    }

    /// The editor pane's planted fault `preview-never`: a Files single click opens a lasting tab.
    pub fn preview_never(self) -> bool {
        self == Self::PreviewNever
    }

    /// The editor pane's planted fault `comments-old-grey`.
    pub fn comments_old_grey(self) -> bool {
        self == Self::CommentsOldGrey
    }

    pub fn close_drops_pending(self) -> bool {
        self == Self::CloseDropsPending
    }

    /// The planted fault `hide-asks`: hiding the editor asks the old close question for its first unsaved file and the pane stays.
    pub fn hide_asks(self) -> bool {
        self == Self::HideAsks
    }

    /// The planted fault `hide-x-closes`: the x at the right end of the tab strip closes the pane and its tabs instead of hiding it.
    pub fn hide_x_closes(self) -> bool {
        self == Self::HideXCloses
    }

    /// The planted fault `palette-hide-closes`: the palette's Hide editor closes the pane instead of hiding it.
    pub fn palette_hide_closes(self) -> bool {
        self == Self::PaletteHideCloses
    }

    /// The planted fault `show-loses-active`: showing a hidden editor makes its first tab the active one.
    pub fn show_loses_active(self) -> bool {
        self == Self::ShowLosesActive
    }

    /// The planted fault `hide-drops-dirty`: hiding the editor throws away its unsaved edits.
    pub fn hide_drops_dirty(self) -> bool {
        self == Self::HideDropsDirty
    }

    /// The planted fault `show-loses-place`: showing a hidden editor puts every cursor and scroll back to the start.
    pub fn show_loses_place(self) -> bool {
        self == Self::ShowLosesPlace
    }

    /// The planted fault `open-stays-hidden`: a file opened beside a hidden editor is added to it, and the pane stays hidden.
    pub fn open_stays_hidden(self) -> bool {
        self == Self::OpenStaysHidden
    }

    /// The planted fault `show-button-always`: the title bar's Show editor button is drawn with no hidden editor.
    pub fn show_button_always(self) -> bool {
        self == Self::ShowButtonAlways
    }

    /// The planted fault `guard-skips-hidden`: the close guard ignores the unsaved files of hidden editors.
    pub fn guard_skips_hidden(self) -> bool {
        self == Self::GuardSkipsHidden
    }

    /// The planted fault `last-tab-hides`: closing an editor's last tab hides the pane instead of closing it.
    pub fn last_tab_hides(self) -> bool {
        self == Self::LastTabHides
    }

    /// A close that never asks, whatever runs in the pane.
    pub fn running_closes(self) -> bool {
        self == Self::RunningCloses
    }

    /// The close question's card laid over the whole window, not only the pane it asks about.
    pub fn shade_covers_all(self) -> bool {
        self == Self::ShadeCoversAll
    }

    /// Background and stopped jobs not counted as something that would be lost.
    pub fn jobs_ignored(self) -> bool {
        self == Self::JobsIgnored
    }

    /// One program from the "Close without asking" list silencing the question for the whole pane.
    pub fn any_listed_silences(self) -> bool {
        self == Self::AnyListedSilences
    }

    /// A close that asks about an idle shell too.
    pub fn idle_asks(self) -> bool {
        self == Self::IdleAsks
    }

    /// The "Close without asking" list matched by the start of a program's name.
    pub fn list_by_prefix(self) -> bool {
        self == Self::ListByPrefix
    }

    /// The "Close without asking" list matched by the title a program set.
    pub fn list_by_title(self) -> bool {
        self == Self::ListByTitle
    }

    /// An agent waiting at its prompt closing without a question.
    pub fn idle_agent_closes(self) -> bool {
        self == Self::IdleAgentCloses
    }

    /// An agent in Blocks not counted as something that would be lost.
    pub fn blocks_agent_ignored(self) -> bool {
        self == Self::BlocksAgentIgnored
    }

    /// Closing a tab asking pane by pane, with the pane's question.
    pub fn one_question_per_pane(self) -> bool {
        self == Self::OneQuestionPerPane
    }

    /// Idle shells listed as rows of the question.
    pub fn idle_listed(self) -> bool {
        self == Self::IdleListed
    }

    /// Ctrl+Shift+W closing a busy pane without a question.
    pub fn key_unasked(self) -> bool {
        self == Self::KeyUnasked
    }

    /// The pane menu's Close pane closing a busy pane without a question.
    pub fn menu_unasked(self) -> bool {
        self == Self::MenuUnasked
    }

    /// The palette's Close pane closing a busy pane without a question.
    pub fn palette_unasked(self) -> bool {
        self == Self::PaletteUnasked
    }

    /// A side tab row's x closing a busy tab without a question.
    pub fn side_x_unasked(self) -> bool {
        self == Self::SideXUnasked
    }

    /// A title bar tab's x closing a busy tab without a question.
    pub fn title_x_unasked(self) -> bool {
        self == Self::TitleXUnasked
    }

    /// Enter in the close question closing instead of keeping.
    pub fn enter_closes(self) -> bool {
        self == Self::EnterCloses
    }

    /// A held Ctrl+Shift+W that repeats answering the question as a second press.
    pub fn repeat_closes(self) -> bool {
        self == Self::RepeatCloses
    }

    /// A second press of Ctrl+Shift+W that does not close.
    pub fn second_press_ignored(self) -> bool {
        self == Self::SecondPressIgnored
    }

    /// A press of Ctrl+Shift+W before the server has answered that closes.
    pub fn early_press_closes(self) -> bool {
        self == Self::EarlyPressCloses
    }

    /// Keys that reach the programs while the question shows.
    pub fn keys_pass_through(self) -> bool {
        self == Self::KeysPassThrough
    }

    /// Mouse events that reach the programs while the question shows.
    pub fn mouse_passes_through(self) -> bool {
        self == Self::MousePassesThrough
    }

    /// A pane judged idle by its last prompt mark, whatever runs in it.
    pub fn trusts_prompt_marks(self) -> bool {
        self == Self::TrustsPromptMarks
    }

    /// The question closing the pane by itself once everything in it has finished.
    pub fn closes_when_finished(self) -> bool {
        self == Self::ClosesWhenFinished
    }

    /// The question's confirm closing the focused pane instead of the one asked about.
    pub fn closes_focused_instead(self) -> bool {
        self == Self::ClosesFocusedInstead
    }

    /// The question staying up after the pane it asks about has gone.
    pub fn question_outlives_pane(self) -> bool {
        self == Self::QuestionOutlivesPane
    }

    /// A close judged by what the window last saw, not by asking the server.
    pub fn stale_view(self) -> bool {
        self == Self::StaleView
    }

    /// A server that does not answer counted as nothing running: the pane closes.
    pub fn silent_server_closes(self) -> bool {
        self == Self::SilentServerCloses
    }

    /// The stop key held back while the close question shows.
    pub fn stop_held_by_question(self) -> bool {
        self == Self::StopHeldByQuestion
    }

    /// The window's own close asking about the panes, which keep running.
    pub fn window_close_asks(self) -> bool {
        self == Self::WindowCloseAsks
    }

    /// The window's own close ending the programs of every pane.
    pub fn window_close_kills(self) -> bool {
        self == Self::WindowCloseKills
    }

    /// exit and Ctrl+D asking before the shell's pane closes.
    pub fn exit_asks(self) -> bool {
        self == Self::ExitAsks
    }

    /// A tab closed over the socket drawing a close question.
    pub fn socket_close_asks(self) -> bool {
        self == Self::SocketCloseAsks
    }

    /// Closing the last pane from the question leaving its programs running.
    pub fn last_pane_kept_running(self) -> bool {
        self == Self::LastPaneKeptRunning
    }

    /// The "Close without asking" list that is ignored.
    pub fn list_ignored(self) -> bool {
        self == Self::ListIgnored
    }

    /// After one confirmed close the next ones closing without a question.
    pub fn answer_remembered(self) -> bool {
        self == Self::AnswerRemembered
    }

    /// A card that grows with its longest row, so its buttons leave the window.
    pub fn buttons_pushed_out(self) -> bool {
        self == Self::ButtonsPushedOut
    }

    /// A compose draft not counted as something that would be lost.
    pub fn draft_ignored(self) -> bool {
        self == Self::DraftIgnored
    }

    /// A box that was opened and holds no text counted as a draft.
    pub fn empty_draft_asks(self) -> bool {
        self == Self::EmptyDraftAsks
    }

    /// Drafts asked about with "Ask before closing" off.
    pub fn draft_ignores_setting(self) -> bool {
        self == Self::DraftIgnoresSetting
    }

    /// The window's own close not asking about drafts.
    pub fn window_draft_ignored(self) -> bool {
        self == Self::WindowDraftIgnored
    }

    /// The window's question about drafts listing what runs in the panes too.
    pub fn window_lists_commands(self) -> bool {
        self == Self::WindowListsCommands
    }

    /// Drafts in the tabs that are not showing left out of the question.
    pub fn hidden_draft_forgotten(self) -> bool {
        self == Self::HiddenDraftForgotten
    }

    /// A window close (the window manager's) that ignores unsaved editor files.
    pub fn wm_close_unguarded(self) -> bool {
        self == Self::WmCloseUnguarded
    }

    /// A title bar tab's x that closes the last terminal with unsaved editor files open.
    pub fn title_x_unguarded(self) -> bool {
        self == Self::TitleXUnguarded
    }

    /// A side tab row's x that closes the last terminal with unsaved editor files open.
    pub fn side_x_unguarded(self) -> bool {
        self == Self::SideXUnguarded
    }

    /// Ctrl+Shift+W that closes the last terminal with unsaved editor files open.
    pub fn close_pane_unguarded(self) -> bool {
        self == Self::ClosePaneUnguarded
    }

    /// The palette's Close pane that closes the last terminal with unsaved editor files open.
    pub fn palette_close_unguarded(self) -> bool {
        self == Self::PaletteCloseUnguarded
    }

    /// A shell that ended (exit, Ctrl+D) closing the window with unsaved editor files open.
    pub fn pane_finished_unguarded(self) -> bool {
        self == Self::PaneFinishedUnguarded
    }

    /// Cancel, after the last shell ended, that opens no new shell.
    pub fn cancel_after_exit_no_shell(self) -> bool {
        self == Self::CancelAfterExitNoShell
    }

    /// One answer to the close question that applies to every unsaved file.
    pub fn one_question_for_all(self) -> bool {
        self == Self::OneQuestionForAll
    }

    /// Closing a terminal that is not the last also stops for unsaved editor files.
    pub fn other_close_asks(self) -> bool {
        self == Self::OtherCloseAsks
    }

    /// The guard for unsaved editor files that the setting "Ask before closing" turns off.
    pub fn guard_follows_setting(self) -> bool {
        self == Self::GuardFollowsSetting
    }

    /// The guard that also stops for editor files that are saved.
    pub fn saved_still_asks(self) -> bool {
        self == Self::SavedStillAsks
    }

    /// The question about running commands that comes before the one about unsaved files.
    pub fn files_after_command(self) -> bool {
        self == Self::FilesAfterCommand
    }

    /// The side column drawn `SIDE_COLUMN_FAULT_EXTRA` wider than its token.
    pub fn side_width(self) -> bool {
        self == Self::SideWidth
    }

    /// The palette's tab switch that switches the window but writes nothing to the settings file.
    pub fn tab_switch_unsaved(self) -> bool {
        self == Self::TabSwitchUnsaved
    }

    /// Projects keyed by their folder's name, so two repositories of one name share a group.
    pub fn group_by_name(self) -> bool {
        self == Self::GroupByName
    }

    /// The Files tree rooted at the focused pane's folder even when grouping per project.
    pub fn tree_ignores_project(self) -> bool {
        self == Self::TreeIgnoresProject
    }

    /// The Files tree drawn in the side tabs' line style, not its own.
    pub fn files_follow_side(self) -> bool {
        self == Self::FilesFollowSide
    }

    /// The Files tree indented 12 a level, as before the hierarchy lines.
    pub fn indent_twelve(self) -> bool {
        self == Self::IndentTwelve
    }

    /// A Files tree line that runs on under its row's name.
    pub fn line_under_name(self) -> bool {
        self == Self::LineUnderName
    }

    /// Git graph colouring each line by its child's level.
    pub fn colour_by_depth_off(self) -> bool {
        self == Self::ColourByDepthOff
    }

    /// Trace's route running on past the closed folder that hides the selected file.
    pub fn trace_through_closed(self) -> bool {
        self == Self::TraceThroughClosed
    }

    /// The Files tree's lines drawn opaque.
    pub fn files_lines_full_opacity(self) -> bool {
        self == Self::FilesLinesFullOpacity
    }

    /// The Files tab's line style picker saving its pick as the side tabs' style.
    pub fn files_picker_writes_side(self) -> bool {
        self == Self::FilesPickerWritesSide
    }

    /// Files tree lines in Settings offering Cards.
    pub fn files_row_offers_cards(self) -> bool {
        self == Self::FilesRowOffersCards
    }

    /// Choosing a project in the switcher focuses its first tab, not its last-focused one.
    pub fn switch_first_tab(self) -> bool {
        self == Self::SwitchFirstTab
    }

    /// Choosing a project in the switcher leaves its header folded or open as it was.
    pub fn switcher_keeps_fold(self) -> bool {
        self == Self::SwitcherKeepsFold
    }

    /// The project switcher says "needs you" for any number of tabs.
    pub fn switcher_needs_singular(self) -> bool {
        self == Self::SwitcherNeedsSingular
    }

    /// A folded project's group counts no pane as needing you.
    pub fn folded_hides_needs(self) -> bool {
        self == Self::FoldedHidesNeeds
    }

    /// A folded project's header says "needs you" for any number of tabs.
    pub fn count_needs_singular(self) -> bool {
        self == Self::CountNeedsSingular
    }

    /// With grouping off the side tabs still draw only the active project's rows.
    pub fn off_still_filters(self) -> bool {
        self == Self::OffStillFilters
    }

    /// Project labels drawn and recorded without escaping.
    pub fn label_raw(self) -> bool {
        self == Self::LabelRaw
    }

    /// A tab keeps the project it was first seen in after its pane changes folder.
    pub fn tab_stuck_in_group(self) -> bool {
        self == Self::TabStuckInGroup
    }

    /// A plain click on a `path:line` opens it, as Ctrl+click does.
    pub fn path_click_no_ctrl(self) -> bool {
        self == Self::PathClickNoCtrl
    }

    /// A relative `path:line` in a pane whose folder is unknown is resolved against the window's own folder.
    pub fn path_cwd_guess(self) -> bool {
        self == Self::PathCwdGuess
    }

    /// A file outside the pane's project opens for editing like any other.
    pub fn outside_writable(self) -> bool {
        self == Self::OutsideWritable
    }

    /// `tools_panel_side` auto puts the tools panel on the left even with side tabs.
    pub fn tools_left_default(self) -> bool {
        self == Self::ToolsLeftDefault
    }

    /// Two panels on one side keep the side tabs at the edge whatever `side_panel_order` says.
    pub fn order_ignored(self) -> bool {
        self == Self::OrderIgnored
    }

    /// A narrow window makes only the panels on the left give way.
    pub fn give_way_by_side(self) -> bool {
        self == Self::GiveWayBySide
    }

    /// Settings' "On the same side" row stays live while the panels sit on different sides.
    pub fn order_row_live(self) -> bool {
        self == Self::OrderRowLive
    }

    /// Whether the planted fault is the one named `name` (never true for an unknown name or with none planted).
    pub fn is(self, name: &str) -> bool {
        self != Self::None && self == Self::from_name(name)
    }

    /// The title bar's Settings button that draws as always but does nothing when clicked.
    pub fn settings_button_dead(self) -> bool {
        self == Self::SettingsButtonDead
    }

    /// A Post-AI change in the settings that is written to the file but not applied to the open window, so its
    /// agent controls stay as they were.
    pub fn post_ai_ignored(self) -> bool {
        self == Self::PostAiIgnored
    }

    /// A status line change in the settings that is written to the file but not applied to the open window, so
    /// the status line stays as it was until a restart. Every other setting still applies live.
    pub fn status_line_not_live(self) -> bool {
        self == Self::StatusLineNotLive
    }

    /// The first key typed after a pane gets the keyboard (a click in its output area, a new split) goes to the
    /// shell instead of the pane's command input, which gets the keys after it.
    pub fn first_key_to_shell(self) -> bool {
        self == Self::FirstKeyToShell
    }

    /// Shift+PageUp, Shift+PageDown, Shift+Home and Shift+End leave the pane's view where it is.
    pub fn scroll_keys_dead(self) -> bool {
        self == Self::ScrollKeysDead
    }

    /// In Classic input mode, a block's header drawn on the grid row of its command, as before headers had a row
    /// of their own, so it covers the prompt and the command's first characters.
    pub fn block_header_over_text(self) -> bool {
        self == Self::BlockHeaderOverText
    }

    /// The side tabs and the tools panel keep their full width at every window width, however few columns that
    /// leaves the panes.
    pub fn panels_never_give_way(self) -> bool {
        self == Self::PanelsNeverGiveWay
    }

    /// The pane focus keys with left and right swapped: the left key moves to the pane on the right and back.
    pub fn pane_focus_swapped(self) -> bool {
        self == Self::PaneFocusSwapped
    }

    /// A theme chosen in Settings that is written to the file but not applied: the window keeps its colours.
    pub fn theme_choice_not_applied(self) -> bool {
        self == Self::ThemeChoiceNotApplied
    }

    /// The theme preview keys (Down and Up) that write the highlighted theme to the file instead of only showing it.
    pub fn preview_saves(self) -> bool {
        self == Self::PreviewSaves
    }

    /// Follow the system turned off that writes theme "dark", whatever theme the window shows.
    pub fn follow_off_forces_dark(self) -> bool {
        self == Self::FollowOffForcesDark
    }

    /// A colour's Reset button that is drawn and takes the click but leaves the colour as it is.
    pub fn color_reset_dead(self) -> bool {
        self == Self::ColorResetDead
    }

    /// Theme export that replaces a file already at the destination instead of refusing it.
    pub fn export_overwrites(self) -> bool {
        self == Self::ExportOverwrites
    }

    /// A terminal colour scheme that is written to terminal_colors but not applied: the panes keep their colours.
    pub fn scheme_not_applied(self) -> bool {
        self == Self::SchemeNotApplied
    }

    /// A click that moves the window's focus to a pane without telling the session server, so workspace_get still
    /// names the pane focused before.
    pub fn click_focus_unsaved(self) -> bool {
        self == Self::ClickFocusUnsaved
    }

    /// Tab in a pane's command input that completes nothing and opens no list.
    pub fn tab_completes_nothing(self) -> bool {
        self == Self::TabCompletesNothing
    }

    /// Keys typed while a command runs kept in the pane's command input instead of going to the program.
    pub fn program_keys_held(self) -> bool {
        self == Self::ProgramKeysHeld
    }

    /// The command input's chips drawn at their full width, pushing the switches after them out of the pane.
    pub fn chips_overflow(self) -> bool {
        self == Self::ChipsOverflow
    }

    /// The command input's fact chips shrink together into stubs when the room is short.
    pub fn chips_stub(self) -> bool {
        self == Self::ChipsStub
    }

    /// The Changes tool's rows as low as a one-line row, their two lines running into the next.
    pub fn change_rows_short(self) -> bool {
        self == Self::ChangeRowsShort
    }

    /// The tools switcher with the usual segment padding, wider than its panel allows.
    pub fn tool_tabs_wide(self) -> bool {
        self == Self::ToolTabsWide
    }

    /// The sticky line naming the oldest block whose command row is off the top, not the one whose output shows.
    pub fn sticky_wrong_block(self) -> bool {
        self == Self::StickyWrongBlock
    }

    /// A block's meta text laid out at its full width, past its pane's edge.
    pub fn meta_overflow(self) -> bool {
        self == Self::MetaOverflow
    }

    /// Settings placed one header height lower when it is opened from the command palette.
    pub fn settings_moves(self) -> bool {
        self == Self::SettingsMoves
    }

    /// A middle click in a pane's command input that pastes nothing.
    pub fn middle_click_dead(self) -> bool {
        self == Self::MiddleClickDead
    }

    /// A session server that fails to start reported only as a startup timeout, without the server's reason.
    pub fn startup_error_hidden(self) -> bool {
        self == Self::StartupErrorHidden
    }

    /// Tab in the command input that completes with Boltty's own completer only, never asking the shell.
    pub fn shell_completion_off(self) -> bool {
        self == Self::ShellCompletionOff
    }

    /// A fresh window with no new_window_panes setting that opens two stacked panes.
    pub fn two_panes_at_start(self) -> bool {
        self == Self::TwoPanesAtStart
    }

    /// A tab whose idle foreground program uses the alternate screen shown as needing you.
    pub fn idle_needs_you(self) -> bool {
        self == Self::IdleNeedsYou
    }

    /// A configuration or runtime folder error printed without the command that fixes it.
    pub fn config_error_no_fix(self) -> bool {
        self == Self::ConfigErrorNoFix
    }

    /// The command palette without its "Find" row.
    pub fn palette_drops_find(self) -> bool {
        self == Self::PaletteDropsFind
    }

    /// Ctrl+Shift+Enter, which opens and closes the compose box, also reaches the pane's program (a plain Enter).
    pub fn compose_key_to_pane(self) -> bool {
        self == Self::ComposeKeyToPane
    }

    /// The compose box model's planted faults.
    pub fn compose_box(self) -> boltty_state::compose_box::Faults {
        boltty_state::compose_box::Faults {
            enter_to_agent: self == Self::ComposeEnterToAgent,
            agent_launched_only: self == Self::ComposeAgentLaunchedOnly,
            sends_into_question: self == Self::ComposeSendsIntoQuestion,
            types_unbracketed: self == Self::ComposeTypesUnbracketed,
            sends_to_secret: self == Self::ComposeSendsToSecret,
        }
    }

    /// The first Ctrl+Enter after the box's program changed sends at once.
    pub fn compose_no_recheck(self) -> bool {
        self == Self::ComposeNoRecheck
    }

    /// Esc pressed in the compose box also reaches the pane's program.
    pub fn compose_keys_leak(self) -> bool {
        self == Self::ComposeKeysLeak
    }

    /// The compose box takes control characters.
    pub fn compose_passes_controls(self) -> bool {
        self == Self::ComposePassesControls
    }

    /// A shell gets a compose draft of its own beside its input's text.
    pub fn compose_two_drafts(self) -> bool {
        self == Self::ComposeTwoDrafts
    }

    /// Compose drafts are written to a file beside the config.
    pub fn compose_saves_draft(self) -> bool {
        self == Self::ComposeSavesDraft
    }

    /// The compose box lies over the terminal, which keeps its rows.
    pub fn compose_covers_terminal(self) -> bool {
        self == Self::ComposeCoversTerminal
    }

    /// The compose box keeps what it sent.
    pub fn compose_keeps_sent_text(self) -> bool {
        self == Self::ComposeKeepsSentText
    }

    /// Without a dictionary the compose box says nothing of it and counts "0 misspelled".
    pub fn compose_claims_checked(self) -> bool {
        self == Self::ComposeClaimsChecked
    }

    /// The compose box checks the spelling of code-like words too.
    pub fn compose_spells_code(self) -> bool {
        self == Self::ComposeSpellsCode
    }

    /// The compose box's soft wrap puts real line ends into the draft.
    pub fn compose_wrap_breaks(self) -> bool {
        self == Self::ComposeWrapBreaks
    }

    /// Ctrl+Z in the compose box empties it.
    pub fn compose_undo_clears(self) -> bool {
        self == Self::ComposeUndoClears
    }

    /// Ctrl+D in the compose box selects the word and adds no caret.
    pub fn compose_ctrl_d_single(self) -> bool {
        self == Self::ComposeCtrlDSingle
    }

    /// Alt+click in the compose box moves the caret instead of adding one.
    pub fn compose_alt_click_moves(self) -> bool {
        self == Self::ComposeAltClickMoves
    }

    /// Alt+Up and Alt+Down in the compose box copy the lines instead of moving them.
    pub fn compose_move_line_copies(self) -> bool {
        self == Self::ComposeMoveLineCopies
    }

    /// Enter in the compose box's find field stops at the last match.
    pub fn compose_find_no_wrap(self) -> bool {
        self == Self::ComposeFindNoWrap
    }

    /// What is typed in the compose box's find field goes into the draft.
    pub fn compose_find_types_text(self) -> bool {
        self == Self::ComposeFindTypesText
    }

    /// Keys typed in the compose box's find field also reach the pane's program.
    pub fn compose_find_leaks(self) -> bool {
        self == Self::ComposeFindLeaks
    }

    /// Esc closes the compose box at once, whatever spelling list, find field or carets are open.
    pub fn compose_esc_closes_first(self) -> bool {
        self == Self::ComposeEscClosesFirst
    }

    /// Settings' section list without its History item.
    pub fn nav_drops_page(self) -> bool {
        self == Self::NavDropsPage
    }

    /// Settings' Close button that draws as always but does nothing when clicked.
    pub fn close_button_dead(self) -> bool {
        self == Self::CloseButtonDead
    }

    /// Settings' rows drawn without the dividers between them.
    pub fn rows_no_dividers(self) -> bool {
        self == Self::RowsNoDividers
    }

    /// Settings' "Open settings file" button that opens nothing.
    pub fn open_settings_file_dead(self) -> bool {
        self == Self::OpenSettingsFileDead
    }

    /// A click on the dim layer behind Settings that leaves Settings open.
    pub fn scrim_click_ignored(self) -> bool {
        self == Self::ScrimClickIgnored
    }

    /// Settings' descriptions kept to one line and cut at the row's edge instead of wrapping.
    pub fn descriptions_cut(self) -> bool {
        self == Self::DescriptionsCut
    }

    /// The Settings panel kept at its full size in a narrow window.
    pub fn settings_fixed_size(self) -> bool {
        self == Self::SettingsFixedSize
    }

    /// The Settings section list and title bar filled square, over the panel's rounded corners.
    pub fn settings_corners_square(self) -> bool {
        self == Self::SettingsCornersSquare
    }

    /// A program's own notification (OSC 9, OSC 777) that neither marks its tab nor reaches the desktop.
    pub fn program_notice_ignored(self) -> bool {
        self == Self::ProgramNoticeIgnored
    }

    /// Kitty images received but never drawn.
    pub fn kitty_image_hidden(self) -> bool {
        self == Self::KittyImageHidden
    }

    /// An image drawn one cell right of its placement.
    pub fn image_offset_by_one(self) -> bool {
        self == Self::ImageOffsetByOne
    }

    /// An image that stays where it was drawn when its text scrolls.
    pub fn image_stays_on_scroll(self) -> bool {
        self == Self::ImageStaysOnScroll
    }

    /// A Kitty delete (a=d) that leaves the image drawn.
    pub fn image_delete_ignored(self) -> bool {
        self == Self::ImageDeleteIgnored
    }

    /// An image's pixels fetched again for each of its placements.
    pub fn image_pixels_per_placement(self) -> bool {
        self == Self::ImagePixelsPerPlacement
    }

    /// Every pane woken by any pane's change, as before per-pane notices.
    pub fn session_wide_notice(self) -> bool {
        self == Self::SessionWideNotice
    }

    /// Panes on hidden tabs fetching every change, as if shown.
    pub fn hidden_panes_fetch(self) -> bool {
        self == Self::HiddenPanesFetch
    }

    /// In a flood a shown pane gathers change notices by asking the server again and again for 4 ms, as before it
    /// slept those 4 ms and asked once.
    pub fn gather_asks(self) -> bool {
        self == Self::GatherAsks
    }

    /// A pane on a hidden tab whose screen is older than the server's keeps asking for change notices, each answered
    /// at once while its program prints, as before it slept between them.
    pub fn hidden_asks(self) -> bool {
        self == Self::HiddenAsks
    }

    /// A pane without an agent asks the server every 200 ms whether one has started, as before the
    /// `agent_started` event.
    pub fn agent_poll(self) -> bool {
        self == Self::AgentPoll
    }

    /// A pane asks `finished_shells` every 250 ms whether its shell has exited, as before its change wait said so.
    pub fn exit_poll(self) -> bool {
        self == Self::ExitPoll
    }

    /// The window learns of a workspace change made elsewhere only from its once-a-second status tick, as before it
    /// waited for the change.
    pub fn workspace_poll(self) -> bool {
        self == Self::WorkspacePoll
    }

    /// The window follows the workspace as before it told being ahead from being behind: whenever the wait's revision
    /// differs from the window's, also when the window's own read is the newer one, it waits a status tick before
    /// asking again, so a change made in that second reaches it only at the next tick.
    pub fn follow_sleeps_when_ahead(self) -> bool {
        self == Self::FollowSleepsWhenAhead
    }

    /// A key that acts on a tab or a pane picks its target from the window's own copy of the workspace without
    /// reading the server's first, and the window learns of changes made elsewhere only from its status tick, so a
    /// switch made elsewhere just before the key is acted on as if it had not happened.
    pub fn split_target_stale(self) -> bool {
        self == Self::SplitTargetStale
    }

    /// A failed answer on the window's workspace lane gives the lane up for good, as before it was retried: from then
    /// on only the status tick follows the workspace. Gates fail the lane with [`lane_fail_once`].
    pub fn lane_ends_on_error(self) -> bool {
        self == Self::LaneEndsOnError
    }

    /// The status tick asks the server one request per pane and kind (terminal_info, input_state, permission_get),
    /// as before the `status` op.
    pub fn status_per_pane(self) -> bool {
        self == Self::StatusPerPane
    }

    /// The status tick reads the side tabs' look and the tab title of each tab's focused pane only, not of the other
    /// panes of a split tab: a focus moved between splits shows the tab under Other until the next tick.
    pub fn split_look_focus_only(self) -> bool {
        self == Self::SplitLookFocusOnly
    }

    /// Images drawn with their red and blue channels swapped.
    pub fn image_channels_swapped(self) -> bool {
        self == Self::ImageChannelsSwapped
    }

    /// Images over the size limits drawn instead of refused.
    pub fn image_limits_off(self) -> bool {
        self == Self::ImageLimitsOff
    }

    /// A window that draws a frame every tick while an image shows.
    pub fn image_idle_redraw(self) -> bool {
        self == Self::ImageIdleRedraw
    }

    /// PI_IMAGE_PROTOCOL set to kitty in panes even when the user set it.
    pub fn pi_protocol_overwritten(self) -> bool {
        self == Self::PiProtocolOverwritten
    }

    /// An iTerm2 inline image that leaves the cursor where it was.
    pub fn iterm2_cursor_stays(self) -> bool {
        self == Self::Iterm2CursorStays
    }

    /// An iTerm2 image's height argument ignored.
    pub fn iterm2_height_ignored(self) -> bool {
        self == Self::Iterm2HeightIgnored
    }

    /// An iTerm2 file sent with inline=0 drawn as an image.
    pub fn iterm2_download_drawn(self) -> bool {
        self == Self::Iterm2DownloadDrawn
    }

    /// A truncated iTerm2 image drawn with what arrived.
    pub fn iterm2_bad_input_drawn(self) -> bool {
        self == Self::Iterm2BadInputDrawn
    }

    /// An animated GIF drawn with its last frame instead of its first.
    pub fn iterm2_gif_last_frame(self) -> bool {
        self == Self::Iterm2GifLastFrame
    }

    /// The dim layer behind Settings drawn at a sixth of its strength.
    pub fn scrim_faint(self) -> bool {
        self == Self::ScrimFaint
    }

    /// A selected segment drawn with the tray's own fill, not raised off it.
    pub fn segment_flat(self) -> bool {
        self == Self::SegmentFlat
    }

    /// The font menu without the first installed monospace family.
    pub fn font_menu_drops_family(self) -> bool {
        self == Self::FontMenuDropsFamily
    }

    /// The font size stepper going past 8 and 32.
    pub fn font_stepper_unbounded(self) -> bool {
        self == Self::FontStepperUnbounded
    }

    /// With block_style cards, the blocks drawn without their cards.
    pub fn cards_hidden(self) -> bool {
        self == Self::CardsHidden
    }

    /// With block_style cards, the quiet blocks' spacing and sticky line kept.
    pub fn cards_breath_on(self) -> bool {
        self == Self::CardsBreathOn
    }

    /// A card's exit badge and duration drawn at the header's left, over the command.
    pub fn card_controls_over_text(self) -> bool {
        self == Self::CardControlsOverText
    }

    /// A block_style change written to the settings file but not applied to the open window.
    pub fn block_style_not_live(self) -> bool {
        self == Self::BlockStyleNotLive
    }

    /// Settings' Appearance page without its Blocks row.
    pub fn blocks_row_missing(self) -> bool {
        self == Self::BlocksRowMissing
    }

    /// A block's action bar that stays after the pointer leaves the block.
    pub fn actions_stay(self) -> bool {
        self == Self::ActionsStay
    }

    /// A block's action bar drawn at the left of its row, over the text.
    pub fn actions_over_text(self) -> bool {
        self == Self::ActionsOverText
    }

    /// Copy command and Copy output that put the text on the clipboard without masking secrets: the session server
    /// reads the same name (boltty_core::faults::copy_unmasked) and keeps the command unmasked, and Copy output reads
    /// the command's raw output.
    pub fn copy_unmasked(self) -> bool {
        self == Self::CopyUnmasked
    }

    /// A Run again action that does nothing.
    pub fn run_again_dead(self) -> bool {
        self == Self::RunAgainDead
    }

    /// Ask agent offered in Post-AI mode too.
    pub fn ask_agent_in_post_ai(self) -> bool {
        self == Self::AskAgentInPostAi
    }

    /// The command input takes a program's line read with echo off (a password) as one with echo on.
    pub fn echo_off_taken(self) -> bool {
        self == Self::EchoOffTaken
    }

    /// node counts as a REPL for the command input also when it runs a script (an agent's TUI).
    pub fn node_any_argv(self) -> bool {
        self == Self::NodeAnyArgv
    }

    /// Enter in a program's line sends without asking the server again who reads.
    pub fn no_enter_recheck(self) -> bool {
        self == Self::NoEnterRecheck
    }

    /// Lines sent to programs join the shell's history instead of the program's own.
    pub fn shared_history(self) -> bool {
        self == Self::SharedHistory
    }

    /// An agent strip over every pane, a plain shell's too.
    pub fn strip_on_shell(self) -> bool {
        self == Self::StripOnShell
    }

    /// A question bar that also types the clicked option's first letter into the pane.
    pub fn bar_types_key(self) -> bool {
        self == Self::BarTypesKey
    }

    /// A question bar that shows in Post-AI mode.
    pub fn postai_hook_bar(self) -> bool {
        self == Self::PostaiHookBar
    }

    /// The agent strip a pixel short: 39 high.
    pub fn agent_strip_39(self) -> bool {
        self == Self::AgentStrip39
    }

    /// A permission card's buttons that Tab never reaches.
    pub fn agent_card_out_of_tab_order(self) -> bool {
        self == Self::AgentCardOutOfTabOrder
    }

    /// A permission card that answers as soon as one of its buttons has the keyboard.
    pub fn approval_on_focus(self) -> bool {
        self == Self::ApprovalOnFocus
    }

    /// A permission card that takes the keyboard from the prompt box when it comes.
    pub fn card_steals_focus(self) -> bool {
        self == Self::CardStealsFocus
    }

    /// Boltty answering a request by itself when its command starts as one allowed always.
    pub fn always_allow_prefix_match(self) -> bool {
        self == Self::AlwaysAllowPrefixMatch
    }

    /// The agent strip shown in Post-AI mode.
    pub fn postai_shows_agent_strip(self) -> bool {
        self == Self::PostaiShowsAgentStrip
    }

    /// The agent view's Terminal side without the transcript.
    pub fn terminal_side_empty(self) -> bool {
        self == Self::TerminalSideEmpty
    }

    /// Every line of a long agent message or output drawn, every frame.
    pub fn agent_redraw_all_rows(self) -> bool {
        self == Self::AgentRedrawAllRows
    }

    /// A permission card kept, buttons and all, after its agent stopped.
    pub fn crash_keeps_card(self) -> bool {
        self == Self::CrashKeepsCard
    }

    /// Shift+Enter in the agent's prompt box sends the prompt.
    pub fn shift_enter_sends(self) -> bool {
        self == Self::ShiftEnterSends
    }

    /// A prompt typed during an agent's turn sent at once instead of waiting for the turn's end.
    pub fn queued_prompt_sent_at_once(self) -> bool {
        self == Self::QueuedPromptSentAtOnce
    }

    /// The agent view's Terminal side copying a selection, and the whole text, without its last line.
    pub fn terminal_copy_wrong(self) -> bool {
        self == Self::TerminalCopyWrong
    }

    /// An open agent tool row drawing its output as the agent sent it: unmasked, control bytes kept, uncut.
    pub fn tool_output_raw(self) -> bool {
        self == Self::ToolOutputRaw
    }

    /// An agent strip drawn 39 px high, a pixel short of its 40.
    pub fn fallback_strip_39(self) -> bool {
        self == Self::FallbackStrip39
    }

    /// An Ask agent action that queues nothing for the agents.
    pub fn ask_agent_not_sent(self) -> bool {
        self == Self::AskAgentNotSent
    }

    /// Ctrl+Shift+F6 and the arrows that give no block action the keyboard.
    pub fn card_keys_dead(self) -> bool {
        self == Self::CardKeysDead
    }

    /// Enter in the input's Agent mode starting the agent in a new pane instead of this one.
    pub fn start_in_new_pane(self) -> bool {
        self == Self::StartInNewPane
    }

    /// Alt+Enter in the input's Agent mode starting the agent in this pane instead of a split.
    pub fn alt_enter_same_pane(self) -> bool {
        self == Self::AltEnterSamePane
    }

    /// Enter in the input's Shell mode starting the first agent tool with the line as its task.
    pub fn shell_mode_starts_agent(self) -> bool {
        self == Self::ShellModeStartsAgent
    }

    /// Ctrl+Shift+G opening nothing.
    pub fn picker_unbound(self) -> bool {
        self == Self::PickerUnbound
    }

    /// The Shell | Agent switch and Agent mode kept in Post-AI mode.
    pub fn postai_agent_mode(self) -> bool {
        self == Self::PostaiAgentMode
    }

    /// An agent whose permission request waits shows as working, not as needing you.
    pub fn pending_not_needs_you(self) -> bool {
        self == Self::PendingNotNeedsYou
    }

    /// An agent's running turn does not show as working.
    pub fn turn_not_working(self) -> bool {
        self == Self::TurnNotWorking
    }

    /// An agent's ended turn stays unread after its pane is seen.
    pub fn done_stays_unread(self) -> bool {
        self == Self::DoneStaysUnread
    }

    /// An agent that stopped with an exit code other than 0 does not show as failed.
    pub fn crash_not_failed(self) -> bool {
        self == Self::CrashNotFailed
    }

    /// The status line counts an agent that needs you as working too.
    pub fn status_agents_miscounted(self) -> bool {
        self == Self::StatusAgentsMiscounted
    }

    /// The status line says "needs you" for any number of agents.
    pub fn status_needs_singular(self) -> bool {
        self == Self::StatusNeedsSingular
    }

    /// The status line draws 2.3.0's separate "N agents" item beside the agent item.
    pub fn status_agents_two_items(self) -> bool {
        self == Self::StatusAgentsTwoItems
    }

    /// The status line's "N with access" also counts the agents running in panes.
    pub fn status_access_miscounted(self) -> bool {
        self == Self::StatusAccessMiscounted
    }

    /// The status line's agent item shows with AI features off.
    pub fn status_agents_in_post_ai(self) -> bool {
        self == Self::StatusAgentsInPostAi
    }

    /// A theme card's name wraps to two lines.
    pub fn theme_name_wraps(self) -> bool {
        self == Self::ThemeNameWraps
    }

    /// A theme card's long name is clipped with no ellipsis.
    pub fn theme_name_no_ellipsis(self) -> bool {
        self == Self::ThemeNameNoEllipsis
    }

    /// A provider's key field sits beside its text, with Show and Save key on a row of their own.
    pub fn key_field_beside_text(self) -> bool {
        self == Self::KeyFieldBesideText
    }

    /// An empty system prompt box draws no placeholder.
    pub fn prompt_no_placeholder(self) -> bool {
        self == Self::PromptNoPlaceholder
    }

    /// The system prompt box keeps one fixed height whatever its text.
    pub fn prompt_box_fixed(self) -> bool {
        self == Self::PromptBoxFixed
    }

    /// A provider card's header has a "Hide" button instead of the fold chevron.
    pub fn card_hide_button(self) -> bool {
        self == Self::CardHideButton
    }

    /// The Agents tool's Changes rows show one line too few added.
    pub fn changes_miscounted(self) -> bool {
        self == Self::ChangesMiscounted
    }

    /// The Agents tool keeps the state it first showed for a pane's agent.
    pub fn tools_agent_state_stale(self) -> bool {
        self == Self::ToolsAgentStateStale
    }

    /// The Agents tool's access switch does nothing when clicked.
    pub fn access_switch_noop(self) -> bool {
        self == Self::AccessSwitchNoop
    }

    /// Side tabs keep their agents' states in Post-AI mode.
    pub fn postai_tab_state(self) -> bool {
        self == Self::PostaiTabState
    }

    /// Settings names the other mode for each agent tool (Blocks for terminal and back).
    pub fn agent_row_mode_swapped(self) -> bool {
        self == Self::AgentRowModeSwapped
    }

    /// Settings offers a button that installs an agent tool's adapter.
    pub fn adapter_install_button(self) -> bool {
        self == Self::AdapterInstallButton
    }

    /// An acp_command set in Settings reaches the file but not the open window.
    pub fn acp_command_not_applied(self) -> bool {
        self == Self::AcpCommandNotApplied
    }

    /// A font_family that is not installed kept as it is, so the text falls back to whatever face the system offers.
    pub fn missing_font_kept(self) -> bool {
        self == Self::MissingFontKept
    }

    /// An emptied acp_command field writes an empty <acp_command> instead of taking it out.
    pub fn acp_command_empty_kept(self) -> bool {
        self == Self::AcpCommandEmptyKept
    }

    /// Tab never reaches the agent tools' fields in Settings.
    pub fn agent_field_out_of_tab_order(self) -> bool {
        self == Self::AgentFieldOutOfTabOrder
    }

    /// Settings shows the agent tool rows in Post-AI mode.
    pub fn postai_agent_tool_rows(self) -> bool {
        self == Self::PostaiAgentToolRows
    }

    /// The controls that take the pointing hand show the arrow instead.
    pub fn cursor_arrow_on_controls(self) -> bool {
        self == Self::CursorArrowOnControls
    }

    /// Fields show the pointing hand instead of the I-beam.
    pub fn field_pointer(self) -> bool {
        self == Self::FieldPointer
    }

    /// A disabled control keeps its kind's cursor instead of not-allowed.
    pub fn disabled_keeps_cursor(self) -> bool {
        self == Self::DisabledKeepsCursor
    }

    /// Terminal text keeps the I-beam while the program captures the mouse.
    pub fn mouse_mode_ibeam(self) -> bool {
        self == Self::MouseModeIbeam
    }

    /// A tab drag keeps whatever cursor is under the pointer instead of the closed hand.
    pub fn tab_drag_arrow(self) -> bool {
        self == Self::TabDragArrow
    }

    /// Split dividers show the arrow instead of their resize cursor.
    pub fn divider_arrow(self) -> bool {
        self == Self::DividerArrow
    }

    /// The input's switch has no Ask segment.
    pub fn ask_segment_missing(self) -> bool {
        self == Self::AskSegmentMissing
    }

    /// A proposed command is sent to the shell with Enter at once.
    pub fn ask_runs_command(self) -> bool {
        self == Self::AskRunsCommand
    }

    /// Esc after a proposal goes back to Ask with the question gone.
    pub fn ask_esc_loses_question(self) -> bool {
        self == Self::AskEscLosesQuestion
    }

    /// Esc while a question waits leaves its answer streaming.
    pub fn ask_esc_keeps_stream(self) -> bool {
        self == Self::AskEscKeepsStream
    }

    /// A model that did not answer empties the input.
    pub fn ask_error_clears_question(self) -> bool {
        self == Self::AskErrorClearsQuestion
    }

    /// Coding work starts the agent at once, without waiting for a choice.
    pub fn coding_starts_agent(self) -> bool {
        self == Self::CodingStartsAgent
    }

    /// An answer with no command is put into the input as it is.
    pub fn ask_puts_prose(self) -> bool {
        self == Self::AskPutsProse
    }

    /// The model chip is left out of the Tab order.
    pub fn ask_chip_out_of_tab_order(self) -> bool {
        self == Self::AskChipOutOfTabOrder
    }

    /// Post-AI mode keeps the Ask segment and Ctrl+Shift+K.
    pub fn postai_ask_segment(self) -> bool {
        self == Self::PostaiAskSegment
    }

    /// A long proposed command scrolls sideways instead of wrapping.
    pub fn input_scrolls_command(self) -> bool {
        self == Self::InputScrollsCommand
    }

    /// Post-AI mode still asks the model.
    pub fn postai_calls_model(self) -> bool {
        self == Self::PostaiCallsModel
    }

    /// The help panel's command card runs its command.
    pub fn panel_runs_card(self) -> bool {
        self == Self::PanelRunsCard
    }

    /// The help panel is 260 wide, the tools panel's width, not 360.
    pub fn help_panel_260(self) -> bool {
        self == Self::HelpPanel260
    }

    /// The help panel keeps one pane's conversation whichever pane has the keyboard.
    pub fn panel_window_wide(self) -> bool {
        self == Self::PanelWindowWide
    }

    /// Command cards get a Run button that runs the command.
    pub fn help_run_button(self) -> bool {
        self == Self::HelpRunButton
    }

    /// Put in input also sends the command to the shell.
    pub fn put_in_input_runs(self) -> bool {
        self == Self::PutInInputRuns
    }

    /// A question's row leaves out what was sent with it.
    pub fn sent_line_missing(self) -> bool {
        self == Self::SentLineMissing
    }

    /// Ask about this sends its question without the block.
    pub fn ask_about_unattached(self) -> bool {
        self == Self::AskAboutUnattached
    }

    /// Ask about this shows on failed blocks only.
    pub fn ask_about_failed_only(self) -> bool {
        self == Self::AskAboutFailedOnly
    }

    /// An answer's control bytes are drawn as they are.
    pub fn help_raw_control_bytes(self) -> bool {
        self == Self::HelpRawControlBytes
    }

    /// An answer's row draws its raw text, fence lines and the commands inside them included, above the cards.
    pub fn help_fence_lines(self) -> bool {
        self == Self::HelpFenceLines
    }

    /// An answer's row draws all its prose first, then all its cards, instead of each card where its block stood.
    pub fn cards_after_prose(self) -> bool {
        self == Self::CardsAfterProse
    }

    /// Ctrl+Shift+Escape does nothing in the window.
    pub fn stop_key_unbound(self) -> bool {
        self == Self::StopKeyUnbound
    }

    /// Stop agents turns the window's switches off but never asks the session server to revoke anything.
    pub fn stop_local_only(self) -> bool {
        self == Self::StopLocalOnly
    }

    /// The side tabs' filter field takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_side_filter(self) -> bool {
        self == Self::StopAfterSideFilter
    }

    /// Settings takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_settings(self) -> bool {
        self == Self::StopAfterSettings
    }

    /// An open context menu takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_popover(self) -> bool {
        self == Self::StopAfterPopover
    }

    /// The open command palette takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_palette(self) -> bool {
        self == Self::StopAfterPalette
    }

    /// The About dialog takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_about(self) -> bool {
        self == Self::StopAfterAbout
    }

    /// The Open file prompt takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_open_file(self) -> bool {
        self == Self::StopAfterOpenFile
    }

    /// The first-start card takes Ctrl+Shift+Escape before the stop sees it.
    pub fn stop_after_first_start(self) -> bool {
        self == Self::StopAfterFirstStart
    }

    /// The palette's Stop agents row does nothing.
    pub fn palette_stop_noop(self) -> bool {
        self == Self::PaletteStopNoop
    }

    /// Stop agents also sends Ctrl-C to every pane.
    pub fn stop_kills_commands(self) -> bool {
        self == Self::StopKillsCommands
    }

    /// Ctrl+Shift+A flips every pane's agent access, not only the focused pane's.
    pub fn toggle_all_panes(self) -> bool {
        self == Self::ToggleAllPanes
    }

    /// Ctrl+Shift+A flips the first pane's agent access, whichever pane is focused.
    pub fn toggle_first_pane(self) -> bool {
        self == Self::ToggleFirstPane
    }

    /// The palette's Pane agent access row does nothing.
    pub fn palette_access_noop(self) -> bool {
        self == Self::PaletteAccessNoop
    }

    /// After Stop agents, Ctrl+Shift+A refuses to grant a pane until Resume agents.
    pub fn toggle_refused_after_stop(self) -> bool {
        self == Self::ToggleRefusedAfterStop
    }

    /// After Stop agents the access switches keep showing what they showed before it.
    pub fn stop_stale_switches(self) -> bool {
        self == Self::StopStaleSwitches
    }

    /// Stop agents shows no notice.
    pub fn stop_no_notice(self) -> bool {
        self == Self::StopNoNotice
    }

    /// The palette's Resume agents row does nothing.
    pub fn resume_noop(self) -> bool {
        self == Self::ResumeNoop
    }

    /// The command cards' buttons are left out of the Tab order.
    pub fn help_card_out_of_tab_order(self) -> bool {
        self == Self::HelpCardOutOfTabOrder
    }

    /// Post-AI mode keeps the help panel, its button and Ask about this.
    pub fn postai_shows_help(self) -> bool {
        self == Self::PostaiShowsHelp
    }

    /// Characters the terminal font lacks are drawn from it anyway, as its box.
    pub fn no_glyph_fallback(self) -> bool {
        self == Self::NoGlyphFallback
    }

    /// A fallback glyph keeps its own width, not fitted to its cell.
    pub fn fallback_unscaled(self) -> bool {
        self == Self::FallbackUnscaled
    }

    /// The fallback face draws the whole terminal, ASCII too.
    pub fn fallback_as_primary(self) -> bool {
        self == Self::FallbackAsPrimary
    }

    /// With no font_family the terminal takes fontconfig's monospace (and lists it as a fallback), as before 2026-11-28.
    pub fn default_uses_fontconfig(self) -> bool {
        self == Self::DefaultUsesFontconfig
    }

    /// With a named font missing, no fallback face is asked.
    pub fn missing_font_no_fallback(self) -> bool {
        self == Self::MissingFontNoFallback
    }

    /// The bundled Nerd Fonts symbols are left out of the fallback faces.
    pub fn bundled_symbols_dropped(self) -> bool {
        self == Self::BundledSymbolsDropped
    }

    /// A hunk under review gets no band.
    pub fn hunk_band_missing(self) -> bool {
        self == Self::HunkBandMissing
    }

    /// The agent's pane never offers Review N changes.
    pub fn review_not_offered(self) -> bool {
        self == Self::ReviewNotOffered
    }

    /// Enter while the text has the keyboard accepts the first waiting hunk.
    pub fn enter_in_text_accepts(self) -> bool {
        self == Self::EnterInTextAccepts
    }

    /// Rejecting a hunk of an edit already on disk writes the old lines to the file at once.
    pub fn reject_writes_disk(self) -> bool {
        self == Self::RejectWritesDisk
    }

    /// A stale hunk's Accept stays enabled and applies it.
    pub fn stale_accepts(self) -> bool {
        self == Self::StaleAccepts
    }

    /// Post-AI mode keeps the review bar and the hunk bands.
    pub fn postai_review(self) -> bool {
        self == Self::PostaiReview
    }

    /// A clean file changed on disk is not reloaded.
    pub fn no_reload(self) -> bool {
        self == Self::NoReload
    }

    /// After Keep mine, a save writes over the other writer's bytes.
    pub fn save_over_conflict(self) -> bool {
        self == Self::SaveOverConflict
    }

    /// A Settings > Editor language server row says found for a command that is not on PATH.
    pub fn settings_row_lies(self) -> bool {
        self == Self::SettingsRowLies
    }

    /// Maple Mono is left out of the bundled fonts.
    pub fn coding_font_dropped(self) -> bool {
        self == Self::CodingFontDropped
    }

    /// Ligatures are drawn with font_ligatures off.
    pub fn ligatures_always(self) -> bool {
        self == Self::LigaturesAlways
    }

    /// Ligatures are not drawn with font_ligatures on.
    pub fn ligatures_never(self) -> bool {
        self == Self::LigaturesNever
    }

    /// The block cursor covers a whole ligature.
    pub fn ligature_cursor_cluster(self) -> bool {
        self == Self::LigatureCursorCluster
    }

    /// A selection inside a ligature takes the whole ligature.
    pub fn ligature_selection_cluster(self) -> bool {
        self == Self::LigatureSelectionCluster
    }

    /// The defaults table says font_ligatures is on.
    pub fn ligatures_default_on(self) -> bool {
        self == Self::LigaturesDefaultOn
    }

    /// Ctrl+K Ctrl+R puts back HEAD's whole file.
    pub fn revert_whole_file(self) -> bool {
        self == Self::RevertWholeFile
    }

    /// The marks column draws no git ticks (the record still lists them).
    pub fn git_ticks_missing(self) -> bool {
        self == Self::GitTicksMissing
    }

    /// A line with a fallback glyph decides "the terminal font has it" by shaping each character alone, as before the fix.
    pub fn fit_primary_glyphs(self) -> bool {
        self == Self::FitPrimaryGlyphs
    }

    /// Every bundled font is given to the text system at start, as before fonts were loaded when chosen.
    pub fn load_all_fonts(self) -> bool {
        self == Self::LoadAllFonts
    }

    /// A bundled font chosen in Settings is not loaded, so the terminal falls back to another family.
    pub fn lazy_font_not_loaded(self) -> bool {
        self == Self::LazyFontNotLoaded
    }

    /// The title bar's Boltty icon is not drawn (its button stays, empty).
    pub fn title_icon_missing(self) -> bool {
        self == Self::TitleIconMissing
    }

    /// The title bar's icon is the scalable master drawing scaled down, not the small-size drawing.
    pub fn icon_from_master(self) -> bool {
        self == Self::IconFromMaster
    }

    /// A click on the title bar's icon opens no menu.
    pub fn app_menu_dead(self) -> bool {
        self == Self::AppMenuDead
    }

    /// The palette has no About Boltty command.
    pub fn palette_no_about(self) -> bool {
        self == Self::PaletteNoAbout
    }

    /// The About dialog shows a fixed version instead of the build's.
    pub fn about_version_stale(self) -> bool {
        self == Self::AboutVersionStale
    }

    /// The About dialog leaves its logo out.
    pub fn about_logo_missing(self) -> bool {
        self == Self::AboutLogoMissing
    }

    /// The About dialog draws in fixed dark colours instead of the theme's.
    pub fn about_raw_colours(self) -> bool {
        self == Self::AboutRawColours
    }

    /// Escape does not close the About dialog.
    pub fn about_esc_dead(self) -> bool {
        self == Self::AboutEscDead
    }

    /// The About dialog draws no credit line.
    pub fn about_credit_missing(self) -> bool {
        self == Self::AboutCreditMissing
    }

    /// The About dialog draws no copyright line.
    pub fn about_copyright_missing(self) -> bool {
        self == Self::AboutCopyrightMissing
    }

    /// A window on a session server that runs another executable says nothing about it at start.
    pub fn build_notice_off(self) -> bool {
        self == Self::BuildNoticeOff
    }

    /// The window never tells the session server which pane has the keyboard.
    pub fn no_focus_report(self) -> bool {
        self == Self::NoFocusReport
    }

    /// A row's Reset to default writes the value it shows instead of taking the key out of the file.
    pub fn reset_keeps_value(self) -> bool {
        self == Self::ResetKeepsValue
    }

    /// Every resettable row offers Reset to default, changed or not.
    pub fn reset_shown_at_default(self) -> bool {
        self == Self::ResetShownAtDefault
    }

    /// Reset page to defaults also takes the user's own data out of the file (AI help's models and choices, the
    /// language servers, the agent tools).
    pub fn page_reset_clears_models(self) -> bool {
        self == Self::PageResetClearsModels
    }

    /// Reset page to defaults takes out every setting of every page, not only the page's own.
    pub fn reset_page_all(self) -> bool {
        self == Self::ResetPageAll
    }

    /// A row shows a value one step off the one the file and the table give (Font size 17 for 16): a default
    /// written a second time, apart from `config::DEFAULTS`.
    pub fn default_twice(self) -> bool {
        self == Self::DefaultTwice
    }

    /// A language server row's Reset to default takes the whole `language_servers` list out, not only its language.
    pub fn row_reset_whole_list(self) -> bool {
        self == Self::RowResetWholeList
    }

    /// A disabled control is drawn at full opacity instead of the rulebook's disabled look (states.disabled).
    pub fn disabled_full_opacity(self) -> bool {
        self == Self::DisabledFullOpacity
    }

    /// Every control's label is drawn one device pixel low.
    pub fn label_low(self) -> bool {
        self == Self::LabelLow
    }

    /// Every paint of the window takes 60 ms longer.
    pub fn slow_paint(self) -> bool {
        self == Self::SlowPaint
    }

    /// Settings > General's AI features switch carries its old label (the mode's name before 2026-11-29) again.
    pub fn ai_features_old_label(self) -> bool {
        self == Self::AiFeaturesOldLabel
    }

    /// The AI features switch shows post_ai itself instead of its opposite.
    pub fn ai_features_inverted(self) -> bool {
        self == Self::AiFeaturesInverted
    }

    /// The window follows an agent look's post_ai even when the look was asked before the window changed it, so a
    /// quick off and on can leave AI features off.
    pub fn stale_look_followed(self) -> bool {
        self == Self::StaleLookFollowed
    }

    /// New tab opens the New worktree dialog.
    pub fn plus_opens_dialog(self) -> bool {
        self == Self::PlusOpensDialog
    }

    /// A disabled worktree entry still opens.
    pub fn disabled_still_opens(self) -> bool {
        self == Self::DisabledStillOpens
    }

    /// With AI features off the worktree dialog still offers agents.
    pub fn ai_off_offers_agents(self) -> bool {
        self == Self::AiOffOffersAgents
    }

    /// The worktree command typed differs from the one shown.
    pub fn shown_differs_from_run(self) -> bool {
        self == Self::ShownDiffersFromRun
    }

    /// Branch names are checked by a simpler rule than git's.
    pub fn mockup_name_rule(self) -> bool {
        self == Self::MockupNameRule
    }

    /// The worktree list runs git status in each worktree.
    pub fn list_runs_git_status(self) -> bool {
        self == Self::ListRunsGitStatus
    }

    /// The worktree dialog runs git worktree add while it is open.
    pub fn dialog_runs_add(self) -> bool {
        self == Self::DialogRunsAdd
    }

    /// Boltty runs git worktree add itself, out of sight.
    pub fn boltty_runs_worktree_add(self) -> bool {
        self == Self::BolttyRunsWorktreeAdd
    }

    /// The branch goes on the command line unquoted.
    pub fn unquoted_branch(self) -> bool {
        self == Self::UnquotedBranch
    }

    /// The repository folder goes on the command line unquoted.
    pub fn unquoted_repo(self) -> bool {
        self == Self::UnquotedRepo
    }

    /// Worktree commands are quoted for POSIX shells in fish too.
    pub fn posix_quoting_in_fish(self) -> bool {
        self == Self::PosixQuotingInFish
    }

    /// A worktree task keeps its control characters.
    pub fn task_controls_kept(self) -> bool {
        self == Self::TaskControlsKept
    }

    /// A worktree task that starts with "-" is accepted.
    pub fn dash_task_accepted(self) -> bool {
        self == Self::DashTaskAccepted
    }

    /// Branch names are drawn and recorded with their bidi characters.
    pub fn bidi_raw(self) -> bool {
        self == Self::BidiRaw
    }

    /// The worktree command's parts run one after another whatever git says.
    pub fn agent_starts_anyway(self) -> bool {
        self == Self::AgentStartsAnyway
    }

    /// An empty existing folder is taken for a new worktree.
    pub fn reuses_empty_folder(self) -> bool {
        self == Self::ReusesEmptyFolder
    }

    /// The worktree folder is not looked at again on Create.
    pub fn folder_checked_once(self) -> bool {
        self == Self::FolderCheckedOnce
    }

    /// The New worktree dialog opens with no field holding the keyboard.
    pub fn dialog_opens_unfocused(self) -> bool {
        self == Self::DialogOpensUnfocused
    }

    /// The New worktree dialog's focused field gets the old wrapper outline around its own, which also takes room.
    pub fn dialog_wrapper_outline(self) -> bool {
        self == Self::DialogWrapperOutline
    }

    /// In the New worktree dialog, Tab moves the keyboard but typing stays in the field it was in.
    pub fn tab_keeps_typing(self) -> bool {
        self == Self::TabKeepsTyping
    }

    /// The window reads no chord from the space key, so Space does nothing where a chord is wanted.
    pub fn space_not_a_chord(self) -> bool {
        self == Self::SpaceNotAChord
    }

    /// The tab rename field ends its rename when a press inside it is released outside.
    pub fn rename_ends_on_drag_out(self) -> bool {
        self == Self::RenameEndsOnDragOut
    }

    /// Split right in the worktree dialog opens a tab.
    pub fn split_ignored(self) -> bool {
        self == Self::SplitIgnored
    }

    /// The worktree_folder setting is ignored.
    pub fn template_ignored(self) -> bool {
        self == Self::TemplateIgnored
    }

    /// Other programs in a worktree's folder do not hold its removal.
    pub fn outside_process_ignored(self) -> bool {
        self == Self::OutsideProcessIgnored
    }

    /// A held Remove still asks.
    pub fn held_clickable(self) -> bool {
        self == Self::HeldClickable
    }

    /// Enter in the Remove question removes.
    pub fn enter_removes(self) -> bool {
        self == Self::EnterRemoves
    }

    /// The worktree removal is forced.
    pub fn remove_forces(self) -> bool {
        self == Self::RemoveForces
    }

    /// The worktree removal also deletes the branch.
    pub fn remove_deletes_branch(self) -> bool {
        self == Self::RemoveDeletesBranch
    }

    /// Boltty runs git worktree remove itself, out of sight.
    pub fn boltty_runs_remove(self) -> bool {
        self == Self::BolttyRunsRemove
    }

    /// The worktree removal's paths go on the command line unquoted.
    pub fn unquoted_remove(self) -> bool {
        self == Self::UnquotedRemove
    }

    /// Remove folder does not look at the ignored files again.
    pub fn stale_ignored_list(self) -> bool {
        self == Self::StaleIgnoredList
    }

    /// The worktree list is read once and remembered.
    pub fn list_remembered(self) -> bool {
        self == Self::ListRemembered
    }

    /// Closing a worktree's last tab removes the worktree.
    pub fn close_removes_worktree(self) -> bool {
        self == Self::CloseRemovesWorktree
    }

    /// An agent's task is quoted for POSIX shells whatever the shell.
    pub fn task_quote_posix_only(self) -> bool {
        self == Self::TaskQuotePosixOnly
    }

    /// An agent's task is quoted for $SHELL, not for the shell that reads the line.
    pub fn task_quote_env_shell(self) -> bool {
        self == Self::TaskQuoteEnvShell
    }

    /// An agent's task is quoted POSIX for a shell whose rules are unknown.
    pub fn task_quote_unknown_as_posix(self) -> bool {
        self == Self::TaskQuoteUnknownAsPosix
    }

    /// An agent's task that starts with "-" is typed.
    pub fn task_dash_typed(self) -> bool {
        self == Self::TaskDashTyped
    }

    /// An agent's task keeps its control characters.
    pub fn task_controls_typed(self) -> bool {
        self == Self::TaskControlsTyped
    }

    /// An agent's command is typed before the new shell's prompt.
    pub fn task_typed_before_prompt(self) -> bool {
        self == Self::TaskTypedBeforePrompt
    }

    /// Enter in Agent or Ask mode sends the text to a program reading a line.
    pub fn agent_text_to_program(self) -> bool {
        self == Self::AgentTextToProgram
    }

    /// Enter in the history panel runs the command too.
    pub fn history_enter_runs(self) -> bool {
        self == Self::HistoryEnterRuns
    }

    /// Ctrl+R opens the history panel whatever the shell binds it to.
    pub fn history_ignores_binding(self) -> bool {
        self == Self::HistoryIgnoresBinding
    }

    /// A line handed over to the shell's own Ctrl+R is sent with Enter.
    pub fn history_handover_enter(self) -> bool {
        self == Self::HistoryHandoverEnter
    }

    /// Ctrl+R opens the history panel over any program.
    pub fn history_grabs_programs(self) -> bool {
        self == Self::HistoryGrabsPrograms
    }

    /// The history panel lists masked commands.
    pub fn history_lists_secrets(self) -> bool {
        self == Self::HistoryListsSecrets
    }

    /// The history panel hides commands by "****" in their text, not by the masked flag.
    pub fn history_hides_by_stars(self) -> bool {
        self == Self::HistoryHidesByStars
    }

    /// The history panel lists agents' commands from the start.
    pub fn history_shows_agents(self) -> bool {
        self == Self::HistoryShowsAgents
    }

    /// The history panel's first scope is This repository.
    pub fn history_starts_in_repository(self) -> bool {
        self == Self::HistoryStartsInRepository
    }

    /// The history panel lists unbroken matches first.
    pub fn history_ranks_matches(self) -> bool {
        self == Self::HistoryRanksMatches
    }

    /// A run both in the history file and in the server's memory counts twice.
    pub fn history_counts_twice(self) -> bool {
        self == Self::HistoryCountsTwice
    }

    /// The history panel reads the history file while drawing.
    pub fn history_reads_on_draw_thread(self) -> bool {
        self == Self::HistoryReadsOnDrawThread
    }

    /// A command taken from the history panel keeps its control characters.
    pub fn history_presses_keys(self) -> bool {
        self == Self::HistoryPressesKeys
    }

    /// Deleting from the history panel removes rows without overwriting their text.
    pub fn history_delete_leaves_text(self) -> bool {
        self == Self::HistoryDeleteLeavesText
    }

    /// Deleting from the history panel removes only the shown run.
    pub fn history_delete_one_run(self) -> bool {
        self == Self::HistoryDeleteOneRun
    }

    /// The first-start card never shows.
    pub fn card_skipped(self) -> bool {
        self == Self::CardSkipped
    }

    /// The first-start card chooses "Turn off" by itself after a second.
    pub fn card_auto_choice(self) -> bool {
        self == Self::CardAutoChoice
    }

    /// The first-start card leaves the keyboard with the pane, so typed keys reach the shell.
    pub fn card_not_modal(self) -> bool {
        self == Self::CardNotModal
    }

    /// The first-start card's answer applies to the window but is not written to the settings file.
    pub fn card_not_saved(self) -> bool {
        self == Self::CardNotSaved
    }

    /// Escape on the first-start card turns AI features off instead of keeping them on.
    pub fn esc_turns_off(self) -> bool {
        self == Self::EscTurnsOff
    }

    /// A settings file without post_ai (the card unanswered) reads as AI features off.
    pub fn no_answer_turns_off(self) -> bool {
        self == Self::NoAnswerTurnsOff
    }

    /// Reset to default on the AI features row writes post_ai true again instead of removing it.
    pub fn reset_keeps_off(self) -> bool {
        self == Self::ResetKeepsOff
    }

    /// The first-start card is drawn in the dark theme's colours whatever the theme.
    pub fn card_raw_colours(self) -> bool {
        self == Self::CardRawColours
    }

    /// The side tabs leave folded projects out, as they did before every project was shown.
    pub fn folded_project_hidden(self) -> bool {
        self == Self::FoldedProjectHidden
    }

    /// A click on a project's header in the side tabs also switches to that project's tab.
    pub fn header_switches_project(self) -> bool {
        self == Self::HeaderSwitchesProject
    }

    /// Showing another tab folds every project but the shown tab's.
    pub fn refold_on_switch(self) -> bool {
        self == Self::RefoldOnSwitch
    }

    /// A folded project lists none of its tabs, the ones that need you included.
    pub fn folded_hides_waiting(self) -> bool {
        self == Self::FoldedHidesWaiting
    }

    /// A click on a side tab's pane row does nothing.
    pub fn pane_row_click_dead(self) -> bool {
        self == Self::PaneRowClickDead
    }

    /// A tab with one pane gets a pane row too.
    pub fn pane_rows_single(self) -> bool {
        self == Self::PaneRowsSingle
    }

    /// The side tabs' filter searches only the shown tab's project.
    pub fn filter_current_project(self) -> bool {
        self == Self::FilterCurrentProject
    }

    /// Ctrl+1..9 count only the tabs drawn, so a folded project's tabs get no number.
    pub fn numbers_skip_folded(self) -> bool {
        self == Self::NumbersSkipFolded
    }

    /// L steps the side tabs' line style also while a terminal has the keyboard.
    pub fn l_in_terminal(self) -> bool {
        self == Self::LInTerminal
    }

    /// The line style picker draws the style it was given but does not write it to the settings file.
    pub fn picker_no_write(self) -> bool {
        self == Self::PickerNoWrite
    }

    /// The Ctrl+Tab switcher lists tabs in list order instead of by recent use.
    pub fn switcher_in_list_order(self) -> bool {
        self == Self::SwitcherInListOrder
    }

    /// The Ctrl+Tab switcher shows each selected tab at once instead of when Ctrl is released.
    pub fn switch_before_release(self) -> bool {
        self == Self::SwitchBeforeRelease
    }

    /// Git graph colours a line by its child's level instead of its parent's.
    pub fn lines_wrong_level_colour(self) -> bool {
        self == Self::LinesWrongLevelColour
    }

    /// A guide's centre sits on a whole pixel, so a 1 px line covers two half-lit columns.
    pub fn guide_off_half_pixel(self) -> bool {
        self == Self::GuideOffHalfPixel
    }

    /// The turn into a child is a quarter circle of 4 px instead of 8.
    pub fn turn_radius_4(self) -> bool {
        self == Self::TurnRadius4
    }

    /// The side tabs' lines are drawn at full opacity.
    pub fn lines_full_opacity(self) -> bool {
        self == Self::LinesFullOpacity
    }

    /// Trace draws no route.
    pub fn trace_route_missing(self) -> bool {
        self == Self::TraceRouteMissing
    }

    /// The Cards style draws the lines too.
    pub fn cards_draw_lines(self) -> bool {
        self == Self::CardsDrawLines
    }

    /// The Off style draws the lines too.
    pub fn off_draws_lines(self) -> bool {
        self == Self::OffDrawsLines
    }

    /// The side tabs forget which projects were open when the window starts again.
    pub fn folds_forgotten_on_restart(self) -> bool {
        self == Self::FoldsForgottenOnRestart
    }

    /// AI help's rows write nothing to the settings file.
    pub fn ai_setting_not_written(self) -> bool {
        self == Self::AiSettingNotWritten
    }

    /// The model editor's Key field records the text typed into it.
    pub fn key_field_records_text(self) -> bool {
        self == Self::KeyFieldRecordsText
    }

    /// Test connection reports the time but not the model ids the server listed.
    pub fn test_connection_no_list(self) -> bool {
        self == Self::TestConnectionNoList
    }

    /// Post-AI mode keeps the AI help page in Settings.
    pub fn postai_ai_page(self) -> bool {
        self == Self::PostaiAiPage
    }

    /// AI help's settings changed in the window never reach the session server.
    pub fn timeout_ignores_config(self) -> bool {
        self == Self::TimeoutIgnoresConfig
    }

    /// General keeps its old start-up greeting switch.
    pub fn greeting_row_kept(self) -> bool {
        self == Self::GreetingRowKept
    }

    /// Themes keeps a colour row for the retired paint colour.
    pub fn paint_row_kept(self) -> bool {
        self == Self::PaintRowKept
    }

    /// The side tabs keep their open and folded projects in a file other than side-folds.json in the state folder.
    pub fn folds_moved(self) -> bool {
        self == Self::FoldsMoved
    }

    /// The window writes the old first-start marker file into the state folder.
    pub fn marker_written(self) -> bool {
        self == Self::MarkerWritten
    }

    /// A dragged tab swaps as soon as the pointer passes its own middle (a small move left reorders the tabs).
    pub fn tab_slot_own_middle(self) -> bool {
        self == Self::TabSlotOwnMiddle
    }

    /// A title-bar tab takes the state dot's room only while the dot shows, so tabs move when it comes or goes.
    pub fn tab_dot_shifts(self) -> bool {
        self == Self::TabDotShifts
    }

    /// Counts show whatever the Change counts setting says.
    pub fn counts_ignore_setting(self) -> bool {
        self == Self::CountsIgnoreSetting
    }

    /// Pane rows carry their tree's count even when the tab's panes share one tree.
    pub fn pane_rows_always(self) -> bool {
        self == Self::PaneRowsAlways
    }

    /// Every tab's tree is read, those of folded projects too.
    pub fn read_hidden_trees(self) -> bool {
        self == Self::ReadHiddenTrees
    }

    /// A tree is read every 100 ms instead of every two seconds.
    pub fn read_every_change(self) -> bool {
        self == Self::ReadEveryChange
    }

    /// A tree is read once and never again.
    pub fn no_watch(self) -> bool {
        self == Self::NoWatch
    }

    /// The count is dropped while its tree is read again.
    pub fn blank_while_reading(self) -> bool {
        self == Self::BlankWhileReading
    }

    /// The window draws a frame for every new change-count read and every newly learned work tree, even when nothing
    /// on screen changes.
    pub fn redraw_unseen_change(self) -> bool {
        self == Self::RedrawUnseenChange
    }

    /// The window's look at the server waits for the Files tool's rows before it shows anything it found, and those
    /// rows walk every file of an ignored folder (boltty-git reads the same fault): the look as it was before.
    pub fn files_hold_the_look(self) -> bool {
        self == Self::FilesHoldTheLook
    }

    /// The Files tree's rows inside an ignored folder get no git state (only the folder's own row is dimmed).
    pub fn ignored_children_plain(self) -> bool {
        self == Self::IgnoredChildrenPlain
    }

    /// A repository that cannot be read keeps the last count it gave.
    pub fn broken_keeps_old_count(self) -> bool {
        self == Self::BrokenKeepsOldCount
    }

    /// The status line never shows the focused pane's count.
    pub fn status_no_changes(self) -> bool {
        self == Self::StatusNoChanges
    }

    /// The row's count is cut with the branch when the row is narrow.
    pub fn count_cut(self) -> bool {
        self == Self::CountCut
    }

    /// The Changes tool lists the tree it first showed, not the focused pane's.
    pub fn list_not_following_focus(self) -> bool {
        self == Self::ListNotFollowingFocus
    }

    /// Enter on a change's band reverts it.
    pub fn band_enter_reverts(self) -> bool {
        self == Self::BandEnterReverts
    }

    /// Revert on an uncommitted change writes the file at once.
    pub fn revert_writes_disk(self) -> bool {
        self == Self::RevertWritesDisk
    }

    /// The Changes list draws file names as they are, controls and all.
    pub fn raw_file_names(self) -> bool {
        self == Self::RawFileNames
    }

    /// A tree is read on the window's own thread.
    pub fn read_on_draw_thread(self) -> bool {
        self == Self::ReadOnDrawThread
    }

    /// Two quick clicks on titles of different tabs start a rename, as if they were on one.
    pub fn rename_on_cross_click(self) -> bool {
        self == Self::RenameOnCrossClick
    }

    /// What is typed in a tab's rename field also reaches the pane that had the keyboard.
    pub fn field_keys_to_pane(self) -> bool {
        self == Self::FieldKeysToPane
    }

    /// A title a program sets replaces a tab's name in its row.
    pub fn osc_overwrites_name(self) -> bool {
        self == Self::OscOverwritesName
    }

    /// A named tab's second line keeps the branch, never the automatic title.
    pub fn second_line_branch(self) -> bool {
        self == Self::SecondLineBranch
    }

    /// The window's title follows the automatic title, not the tab's name.
    pub fn window_title_auto(self) -> bool {
        self == Self::WindowTitleAuto
    }

    /// A window shows only the names it saw set; names already saved when it starts stay hidden.
    pub fn name_window_only(self) -> bool {
        self == Self::NameWindowOnly
    }

    /// Naming a tab names its panes' rows too.
    pub fn rename_names_panes(self) -> bool {
        self == Self::RenameNamesPanes
    }

    fn hit(self, painted: DeviceBox) -> DeviceBox {
        if self.hit_larger() {
            let grow = HIT_LARGER_DEVICE_PX;
            [
                painted[0] - grow,
                painted[1] - grow,
                painted[2] + 2 * grow,
                painted[3] + 2 * grow,
            ]
        } else {
            painted
        }
    }
}

/// How a control fired: `release` for a mouse click, `key` for Enter or Space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Release,
    Key,
}

impl Via {
    pub fn of(event: &ClickEvent) -> Self {
        if matches!(event, ClickEvent::Keyboard(_)) {
            Self::Key
        } else {
            Self::Release
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Key => "key",
        }
    }
}

/// A part of a control measured on its own: the label text, the icon, or a theme card's check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Label,
    Icon,
    Check,
    /// A part a control's owner draws in its content and measures itself (a tool row's verb and target), written
    /// under this name in the control's line.
    Named(&'static str),
}

/// What the builder of a control says about it; the rest is measured.
#[derive(Clone, PartialEq)]
pub struct ControlSpec {
    pub screen: &'static str,
    pub id: u32,
    pub kind: &'static str,
    pub label: String,
    pub enabled: bool,
    pub group: Option<&'static str>,
    pub axis: Option<&'static str>,
    pub checked: Option<bool>,
    pub primary: bool,
    pub focus: Option<FocusHandle>,
    /// A field's text as typed now; written as `field_text` for fields only.
    pub field_text: Option<String>,
    /// The shortcut the control shows beside its label (a palette row's, the search box's), as the key table spells
    /// it; written as `keys` when there is one.
    pub keys: Option<String>,
    /// A muted word at a menu item's right end (a style that is the default); written as `detail` when set.
    pub detail: Option<String>,
    /// A slider's `[value, min, max]`, written as `value`, `min` and `max`.
    pub slider: Option<[f64; 3]>,
    /// The control lies in its screen's scrolling body (see [`ControlRecord::screen_body`]).
    pub scrolls: bool,
    /// The cursor the window set over the control, as its CSS name (see [`cursor_name`]); written as `cursor`.
    pub cursor: &'static str,
    /// The words shown under the pointer (a Settings row's "Reset to default: 4"); written as `tooltip` when set.
    pub tooltip: Option<String>,
    /// For a theme card only: whether its check is the faint one of a saved theme. Written as `saved`, with the
    /// check's box as `check` (`[0,0,0,0]` while there is none).
    pub saved: Option<bool>,
    /// The corner the control is painted with, logical px; written as `radius`.
    pub radius: f32,
    /// The control may be narrower than its content (`Control::shrinks`): its box gives way to a narrow column.
    pub shrinks: bool,
    /// Further fields of the control's line, each written as it is (a theme card's `name_shown` and `name_lines`,
    /// a text area's `placeholder`).
    pub extra: serde_json::Map<String, Value>,
    /// Further fields its owner writes into the control's line (a tool row's `tool_kind`, `verb` and `target`).
    pub fields: Option<serde_json::Map<String, Value>>,
}

/// A cursor's name in the record: the CSS cursor value gpui's [`CursorStyle`] corresponds to.
pub fn cursor_name(style: CursorStyle) -> &'static str {
    match style {
        CursorStyle::IBeam => "text",
        CursorStyle::PointingHand => "pointer",
        CursorStyle::OperationNotAllowed => "not-allowed",
        CursorStyle::ClosedHand => "grabbing",
        CursorStyle::ResizeLeftRight => "ew-resize",
        CursorStyle::ResizeUpDown => "ns-resize",
        _ => "default",
    }
}

/// One control as measured in the frame being drawn.
#[derive(Clone, PartialEq)]
struct Entry {
    spec: ControlSpec,
    painted: DeviceBox,
    hit: DeviceBox,
    state: &'static str,
    focused: bool,
}

type Key = (&'static str, u32);

#[derive(Clone, Default, PartialEq)]
struct Frame {
    controls: Vec<Entry>,
    parts: BTreeMap<(&'static str, u32, Part), DeviceBox>,
    landmarks: BTreeMap<(&'static str, u32), DeviceBox>,
    /// The rounded surfaces drawn in the frame (popovers, dialogs, cards): their boxes and radii, numbered per name in
    /// the order they were painted.
    surfaces: BTreeMap<(&'static str, u32), (DeviceBox, f32)>,
    /// The words a landmark shows, for the landmarks that carry text.
    landmark_texts: BTreeMap<(&'static str, u32), String>,
    /// Further fields a landmark's line carries (the side tabs' rows: tab, sub, mark, state and the rest).
    landmark_fields: BTreeMap<(&'static str, u32), serde_json::Map<String, Value>>,
    /// Each open popover's `popover` object, by the screen it belongs to.
    popovers: BTreeMap<&'static str, Value>,
    /// The box of a screen's scrolling body: its controls that scroll are `visible` only inside it.
    bodies: BTreeMap<&'static str, DeviceBox>,
    /// Further fields of a screen's line (Settings' `page` and `scroll`).
    screen_fields: BTreeMap<&'static str, serde_json::Map<String, Value>>,
    /// The moving elements drawn in the frame, by name and key: their `motion` lines' fields.
    motions: BTreeMap<(&'static str, String), serde_json::Map<String, Value>>,
    /// For a motion key several elements share, when the motion of the element holding its line began.
    motion_starts: BTreeMap<(&'static str, String), f64>,
    keyboard: bool,
    scale: f32,
    /// The frame's changes are written (`flush`); a surface painted after that, such as a tooltip, which gpui paints
    /// after every deferred element, writes its own line.
    flushed: bool,
    /// The surfaces painted after the frame's changes were written.
    late: BTreeSet<String>,
}

impl Frame {
    /// What this frame holds that `before` did not: the controls added since, and the entries added or changed. The
    /// frame-wide fields (keyboard, scale, flushed, late) are left out.
    fn written_since(&self, before: &Frame) -> Frame {
        fn changed<K: Ord + Clone, V: PartialEq + Clone>(
            now: &BTreeMap<K, V>,
            before: &BTreeMap<K, V>,
        ) -> BTreeMap<K, V> {
            now.iter()
                .filter(|(key, value)| before.get(*key) != Some(*value))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        }
        Frame {
            controls: self
                .controls
                .get(before.controls.len()..)
                .unwrap_or_default()
                .to_vec(),
            parts: changed(&self.parts, &before.parts),
            landmarks: changed(&self.landmarks, &before.landmarks),
            surfaces: changed(&self.surfaces, &before.surfaces),
            landmark_texts: changed(&self.landmark_texts, &before.landmark_texts),
            landmark_fields: changed(&self.landmark_fields, &before.landmark_fields),
            popovers: changed(&self.popovers, &before.popovers),
            bodies: changed(&self.bodies, &before.bodies),
            screen_fields: changed(&self.screen_fields, &before.screen_fields),
            motions: changed(&self.motions, &before.motions),
            motion_starts: changed(&self.motion_starts, &before.motion_starts),
            ..Frame::default()
        }
    }

    /// Adds what `written` holds: its controls at `at` among this frame's (at the end without a place), its entries
    /// over this frame's.
    fn add(&mut self, written: &Frame, at: Option<usize>) {
        let at = at.unwrap_or(self.controls.len()).min(self.controls.len());
        self.controls
            .splice(at..at, written.controls.iter().cloned());
        self.parts
            .extend(written.parts.iter().map(|(k, v)| (*k, *v)));
        self.landmarks
            .extend(written.landmarks.iter().map(|(k, v)| (*k, *v)));
        self.surfaces
            .extend(written.surfaces.iter().map(|(k, v)| (*k, *v)));
        self.landmark_texts
            .extend(written.landmark_texts.iter().map(|(k, v)| (*k, v.clone())));
        self.landmark_fields
            .extend(written.landmark_fields.iter().map(|(k, v)| (*k, v.clone())));
        self.popovers
            .extend(written.popovers.iter().map(|(k, v)| (*k, v.clone())));
        self.bodies
            .extend(written.bodies.iter().map(|(k, v)| (*k, *v)));
        self.screen_fields
            .extend(written.screen_fields.iter().map(|(k, v)| (*k, v.clone())));
        self.motions
            .extend(written.motions.iter().map(|(k, v)| (k.clone(), v.clone())));
        self.motion_starts
            .extend(written.motion_starts.iter().map(|(k, v)| (k.clone(), *v)));
    }
}

/// What a cached view writes into the record. A frame that reuses the view runs none of its code, so what it wrote
/// the last time it was drawn is carried into that frame, at the place of its marker.
/// A cached slot's name in the control record: static for fixed views, owned for per-row views.
pub type SlotName = Cow<'static, str>;

#[derive(Default)]
struct Slot {
    /// What the view wrote the last frame it was drawn: its build and its paint.
    kept: Frame,
    /// What it has written in the frame being drawn, when that frame draws it.
    written: Frame,
    /// The frame being drawn draws the view (rather than reusing it).
    drawn: bool,
    /// The record as it was when the view's build or paint began.
    before: Option<Frame>,
    /// Where the view's controls go among the frame's controls: the number before its marker.
    at: Option<usize>,
    /// Order in which markers painted in this frame, to preserve order when consecutive slots share `at`.
    seq: u64,
    /// Optional enclosing cached view that snapshots its full frame after this child settles.
    parent: Option<SlotName>,
    /// Under the cache check: this frame would have reused the view, so what it writes now must be what it kept.
    expect_same: bool,
}

struct Writer {
    out: Box<dyn Write>,
    faults: Faults,
    /// The last text written for each screen and landmark, so only changes are written.
    last: BTreeMap<String, String>,
    screens: BTreeSet<&'static str>,
    pressed: Option<Key>,
    frame: Frame,
    /// The surfaces the last frame painted after its changes were written: this frame's write leaves them be, since
    /// they may be painted late again; one not painted again is written gone when the next frame begins.
    late_before: BTreeSet<String>,
    /// The window this writer records when the process has more than one (the help window's is `help`): written as
    /// `window` on every landmark line. None for the main window, whose lines carry no `window`.
    window: Option<&'static str>,
    /// Frames written under the test clock so far, for the `frame` lines' numbers.
    frames: u64,
    /// Monotonic counter of slot markers painted in the current frame.
    marker_seq: u64,
    /// Cached views' writes, by view (see [`Slot`]).
    slots: BTreeMap<SlotName, Slot>,
}

/// The record's handle: cheap to clone, and inert when the record is off.
#[derive(Clone, Default)]
pub struct ControlRecord(Option<Rc<RefCell<Writer>>>);

impl ControlRecord {
    /// On when `BOLTTY_CONTROL_RECORD` names a file, which is created or appended to.
    pub fn from_environment() -> io::Result<Self> {
        Self::from_path(
            std::env::var_os(RECORD_VARIABLE)
                .map(PathBuf::from)
                .as_deref(),
        )
    }

    /// On when given a path; the same as the environment variable, for callers and tests that pass it.
    pub fn from_path(path: Option<&Path>) -> io::Result<Self> {
        let Some(path) = path else {
            return Ok(Self(None));
        };
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("opening the control record {}: {error}", path.display()),
                )
            })?;
        Ok(Self::to_writer(Box::new(file)))
    }

    fn to_writer(out: Box<dyn Write>) -> Self {
        let writer = Writer {
            out,
            faults: Faults::from_environment(),
            last: BTreeMap::new(),
            screens: BTreeSet::new(),
            pressed: None,
            frame: Frame::default(),
            late_before: BTreeSet::new(),
            window: None,
            frames: 0,
            marker_seq: 0,
            slots: BTreeMap::new(),
        };
        Self(Some(Rc::new(RefCell::new(writer))))
    }

    /// A record for another window of this process, written to the same file as this one: its landmark lines carry
    /// `window` (`name`), and it keeps its own frames, so the two windows' lines never mix. Off when this one is off.
    pub fn for_window(&self, name: &'static str) -> Self {
        if self.0.is_none() {
            return Self(None);
        }
        match Self::from_environment() {
            Ok(record) => {
                if let Some(writer) = &record.0 {
                    writer.borrow_mut().window = Some(name);
                }
                record
            }
            Err(error) => {
                eprintln!("{error}");
                Self(None)
            }
        }
    }

    /// Writes at once, outside any frame, that these landmarks are gone and that no control of the record's screens
    /// is drawn: for a window that closes, which draws no further frame to say so.
    pub fn write_gone_now(&self, landmarks: &[(&'static str, u32)]) {
        let Some(writer) = &self.0 else { return };
        self.begin_frame();
        let mut writer = writer.borrow_mut();
        for &(name, index) in landmarks {
            writer.frame.landmarks.insert((name, index), [0, 0, 0, 0]);
        }
        if let Err(error) = writer.write_changes() {
            eprintln!("writing the control record: {error}");
        }
    }

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }

    /// The planted faults of this run; none unless the build has `control-faults` and the variable names one.
    pub fn faults(&self) -> Faults {
        self.0
            .as_ref()
            .map_or_else(Faults::default, |writer| writer.borrow().faults)
    }

    /// Called once at the start of every frame the window draws, before its controls are laid out.
    pub fn begin_frame(&self) {
        if let Some(writer) = &self.0 {
            let mut writer = writer.borrow_mut();
            let Writer {
                frame, late_before, ..
            } = &mut *writer;
            let drawn = |key: &String| {
                frame.late.contains(key)
                    || frame
                        .surfaces
                        .keys()
                        .any(|(name, index)| format!("surface {name} {index}") == *key)
            };
            let gone: Vec<String> = late_before
                .iter()
                .filter(|key| !drawn(key))
                .cloned()
                .collect();
            *late_before = std::mem::take(&mut frame.late);
            writer.frame = Frame::default();
            writer.marker_seq = 0;
            for slot in writer.slots.values_mut() {
                slot.written = Frame::default();
                slot.drawn = false;
                slot.before = None;
                slot.at = None;
                slot.seq = 0;
                slot.expect_same = false;
            }
            for key in gone {
                if let Err(error) = writer.write_gone(&key) {
                    eprintln!("writing the control record: {error}");
                }
            }
        }
    }

    /// Wraps a control: the control itself, plus a measuring child over its outer bounds.
    pub fn wrap(&self, spec: ControlSpec, control: impl IntoElement) -> AnyElement {
        self.wrap_inset(spec, control, None)
    }

    /// Wraps a control whose hit area is larger than its painted box: `inset` is how far (logical px, x and y) the
    /// painted box lies inside the hit area on each side; None when the two are the same.
    pub fn wrap_inset(
        &self,
        spec: ControlSpec,
        control: impl IntoElement,
        inset: Option<(f32, f32)>,
    ) -> AnyElement {
        let spec_shrinks = spec.shrinks;
        let Some(writer) = self.0.clone() else {
            return control.into_any_element();
        };
        // The planted `closed-dialog-hit-mismatch` grows the closed windows list's hit boxes past what is drawn, as
        // `hit-larger` does for every control.
        let faults = if spec.screen == "closed-windows" && self.faults().is("closed-dialog-hit-mismatch") {
            Faults::HitLarger
        } else {
            self.faults()
        };
        let overlay = canvas(
            move |bounds, window, _| {
                let scale = window.scale_factor();
                let [x, y, w, h] = logical_of(bounds);
                let (dx, dy) = inset.unwrap_or_default();
                let painted = device_box([x + dx, y + dy, w - 2.0 * dx, h - 2.0 * dy], scale);
                let hit = if inset.is_some() {
                    faults.hit(device_box([x, y, w, h], scale))
                } else {
                    faults.hit(painted)
                };
                let hit_bounds = Bounds::new(
                    point(px(hit[0] as f32 / scale), px(hit[1] as f32 / scale)),
                    size(px(hit[2] as f32 / scale), px(hit[3] as f32 / scale)),
                );
                (
                    window.insert_hitbox(hit_bounds, HitboxBehavior::Normal),
                    painted,
                    hit,
                )
            },
            move |_, (hitbox, painted, hit), window, _| {
                measure_control(&writer, spec, &hitbox, painted, hit, window);
            },
        )
        .size_full();
        let wrapper = div().relative();
        // A control that gives way to a narrow column may shrink below its content's width; others keep it.
        let wrapper = if spec_shrinks {
            wrapper.min_w_0().max_w_full().flex_shrink(1.0)
        } else {
            wrapper.flex_none()
        };
        wrapper
            .child(control)
            .child(div().absolute().top_0().left_0().size_full().child(overlay))
            .into_any_element()
    }

    /// A measuring child for the label or the icon of a control: place it, absolute and full size, inside the
    /// element that holds the text or the icon.
    pub fn part(&self, screen: &'static str, id: u32, part: Part) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let measured = device_box(logical_of(bounds), window.scale_factor());
                writer
                    .borrow_mut()
                    .frame
                    .parts
                    .insert((screen, id, part), measured);
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A part of a control whose box the caller measured while painting this frame.
    pub fn measured_part(&self, screen: &'static str, id: u32, part: Part, bounds: Bounds<Pixels>, scale: f32) {
        if let Some(writer) = &self.0 {
            writer.borrow_mut().frame.parts.insert((screen, id, part), device_box_of(bounds, scale));
        }
    }

    /// A landmark whose box the caller measured while painting this frame, its line carrying `fields`.
    pub fn measured_landmark(
        &self,
        name: &'static str,
        index: u32,
        bounds: Bounds<Pixels>,
        scale: f32,
        fields: serde_json::Map<String, Value>,
    ) {
        if let Some(writer) = &self.0 {
            let mut writer = writer.borrow_mut();
            let measured = device_box_of(bounds, scale);
            writer.frame.landmarks.insert((name, index), measured);
            writer.frame.landmark_fields.insert((name, index), fields);
        }
    }

    /// A landmark whose box the caller measured while painting this frame, carrying both text and fields.
    pub fn measured_landmark_with_text_and_fields(
        &self,
        name: &'static str,
        index: u32,
        bounds: Bounds<Pixels>,
        scale: f32,
        text: String,
        fields: serde_json::Map<String, Value>,
    ) {
        if let Some(writer) = &self.0 {
            let mut writer = writer.borrow_mut();
            let measured = device_box_of(bounds, scale);
            writer.frame.landmarks.insert((name, index), measured);
            writer.frame.landmark_texts.insert((name, index), text);
            writer.frame.landmark_fields.insert((name, index), fields);
        }
    }

    /// A control whose box the caller computed while painting a culled off-screen section, recorded at rest.
    pub fn measured_control(&self, spec: ControlSpec, bounds: Bounds<Pixels>, scale: f32) {
        if let Some(writer) = &self.0 {
            let mut inner = writer.borrow_mut();
            let painted = device_box_of(bounds, scale);
            let state = if spec.enabled { "rest" } else { "disabled" };
            inner.screens.insert(spec.screen);
            inner.frame.controls.push(Entry {
                spec,
                painted,
                hit: painted,
                state,
                focused: false,
            });
        }
    }

    /// A measuring child for a landmark (`title-bar`, `status-line`, `pane`, `status-count`, `meta-text`,
    /// `pane-text`): place it, absolute and full size, inside the element it names.
    pub fn landmark(&self, name: &'static str, index: u32) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let measured = device_box(logical_of(bounds), window.scale_factor());
                writer
                    .borrow_mut()
                    .frame
                    .landmarks
                    .insert((name, index), measured);
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A measuring child that writes its box into `field` of landmark (`name`, `index`)'s line, for a box inside a
    /// landmark that is measured as a whole (a row's title). Place it, absolute and full size, inside the element.
    pub fn landmark_box_field(
        &self,
        name: &'static str,
        index: u32,
        field: &'static str,
    ) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let measured = device_box(logical_of(bounds), window.scale_factor());
                writer
                    .borrow_mut()
                    .frame
                    .landmark_fields
                    .entry((name, index))
                    .or_default()
                    .insert(field.into(), json!(measured));
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A measuring child that writes into `field` of landmark (`name`, `index`)'s line how many lines of
    /// `line_height` logical px the element it is placed in takes (a description's). Place it, absolute and full size,
    /// inside the element.
    pub fn landmark_lines_field(
        &self,
        name: &'static str,
        index: u32,
        field: &'static str,
        line_height: f32,
    ) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), _, _| {
                let lines = (f32::from(bounds.size.height) / line_height).round() as u32;
                writer
                    .borrow_mut()
                    .frame
                    .landmark_fields
                    .entry((name, index))
                    .or_default()
                    .insert(field.into(), json!(lines));
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A measuring child for a rounded surface (a popover, a dialog, a card): place it inside the surface's own
    /// element, one without a border (a bordered element measures the box inside its border). Its line gives the
    /// surface's box and the `radius` it is painted with (logical px, at most half the box's shorter side, as a
    /// corner is drawn); surfaces of one name are numbered in the order they are painted.
    pub fn surface(&self, name: &'static str, radius: f32) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let logical = logical_of(bounds);
                let measured = device_box(logical, window.scale_factor());
                let radius = radius.min(logical[2].min(logical[3]) / 2.0);
                let mut writer = writer.borrow_mut();
                let surfaces = &mut writer.frame.surfaces;
                let index = surfaces.keys().filter(|(drawn, _)| *drawn == name).count() as u32;
                surfaces.insert((name, index), (measured, radius));
                // Painted after the frame's changes were written: write them again for this one.
                if writer.frame.flushed {
                    writer.frame.late.insert(format!("surface {name} {index}"));
                    if let Err(error) = writer.write_changes() {
                        eprintln!("writing the control record: {error}");
                    }
                }
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A landmark with its words (`text`) for something gpui may paint after the frame's changes were written, such
    /// as a tooltip: it writes its own line then, and once a frame no longer paints it, it is written absent.
    pub fn late_landmark(&self, name: &'static str, index: u32, text: String) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let measured = device_box(logical_of(bounds), window.scale_factor());
                let mut writer = writer.borrow_mut();
                writer.frame.landmarks.insert((name, index), measured);
                writer
                    .frame
                    .landmark_texts
                    .insert((name, index), text.clone());
                writer.frame.late.insert(format!("landmark {name} {index}"));
                if writer.frame.flushed
                    && let Err(error) = writer.write_changes()
                {
                    eprintln!("writing the control record: {error}");
                }
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A landmark that also records the words it shows (`text` in its line).
    pub fn landmark_with_text(&self, name: &'static str, index: u32, text: String) -> AnyElement {
        if let Some(writer) = &self.0 {
            writer
                .borrow_mut()
                .frame
                .landmark_texts
                .insert((name, index), text);
        }
        self.landmark(name, index)
    }

    /// A landmark whose line also carries `fields` (each written next to `box`).
    pub fn landmark_with_fields(
        &self,
        name: &'static str,
        index: u32,
        fields: serde_json::Map<String, Value>,
    ) -> AnyElement {
        self.set_landmark_fields(name, index, fields);
        self.landmark(name, index)
    }

    /// Fields for a landmark's line, whether it is measured on screen or written absent.
    pub fn set_landmark_fields(
        &self,
        name: &'static str,
        index: u32,
        fields: serde_json::Map<String, Value>,
    ) {
        if let Some(writer) = &self.0 {
            writer
                .borrow_mut()
                .frame
                .landmark_fields
                .insert((name, index), fields);
        }
    }

    /// One field of a landmark's line, set while the frame is painted (a value only known at paint time, such as
    /// the words that fitted and their box); the landmark's other fields stay.
    pub fn set_landmark_field(
        &self,
        name: &'static str,
        index: u32,
        field: &'static str,
        value: Value,
    ) {
        if let Some(writer) = &self.0 {
            writer
                .borrow_mut()
                .frame
                .landmark_fields
                .entry((name, index))
                .or_default()
                .insert(field.into(), value);
        }
    }

    /// The words a landmark's line carries (`text`), whether it is measured on screen or written absent.
    pub fn set_landmark_text(&self, name: &'static str, index: u32, text: String) {
        if let Some(writer) = &self.0 {
            writer
                .borrow_mut()
                .frame
                .landmark_texts
                .insert((name, index), text);
        }
    }

    /// Writes a screen's line from the first frame on, with no controls until the screen draws some, so a gate sees
    /// the screen closed before it ever opens.
    pub fn declare_screen(&self, screen: &'static str) {
        if let Some(writer) = &self.0 {
            writer.borrow_mut().screens.insert(screen);
        }
    }

    /// Fields a screen's line carries in this frame, next to its controls.
    pub fn set_screen_fields(&self, screen: &'static str, fields: serde_json::Map<String, Value>) {
        if let Some(writer) = &self.0 {
            writer
                .borrow_mut()
                .frame
                .screen_fields
                .insert(screen, fields);
        }
    }

    /// A measuring child for a screen's scrolling body: place it, absolute and full size, inside the element that
    /// clips the body. Every control of the screen is then written with `visible`: true for a control that does not
    /// scroll, and for one that does only while its whole box lies inside the body.
    pub fn screen_body(&self, screen: &'static str) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let measured = device_box(logical_of(bounds), window.scale_factor());
                writer.borrow_mut().frame.bodies.insert(screen, measured);
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// A landmark not on screen in this frame: written as an empty box at the window's corner, unless something drawn
    /// later in the frame measures it.
    pub fn landmark_absent(&self, name: &'static str, index: u32) {
        if let Some(writer) = &self.0 {
            writer
                .borrow_mut()
                .frame
                .landmarks
                .insert((name, index), [0, 0, 0, 0]);
        }
    }

    /// A measuring child for a popover: place it, absolute and full size, inside the element that holds the popover's
    /// outer box (its border included). It writes the screen line's `popover` object: that box, the opener's box
    /// (`opener`, logical `[x, y, w, h]` in the window), and the opener's control id or pane id.
    pub fn popover(
        &self,
        screen: &'static str,
        opener: [f32; 4],
        opener_id: Option<u32>,
        opener_pane: Option<String>,
    ) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let scale = window.scale_factor();
                let line = json!({
                    "box": device_box(logical_of(bounds), scale), "opener": device_box(opener, scale),
                    "opener_id": opener_id, "opener_pane": opener_pane,
                });
                let mut writer = writer.borrow_mut();
                writer.screens.insert(screen);
                writer.frame.popovers.insert(screen, line);
            },
        )
        .size_full();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(overlay)
            .into_any_element()
    }

    /// Placed in the window: when the frame has drawn, writes what changed since the last one. It is deferred behind
    /// every other deferred element (popovers paint after the window's own tree), so their controls are measured
    /// before it writes.
    pub fn flush(&self) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        deferred(canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let mut writer = writer.borrow_mut();
                writer.frame.keyboard = window.last_input_was_keyboard();
                writer.frame.scale = window.scale_factor();
                writer.settle_slots();
                if let Err(error) = writer.write_changes().and_then(|()| writer.write_motions()) {
                    eprintln!("writing the control record: {error}");
                }
                // Under the test clock every frame ends with its own line, after every other line of the frame.
                if crate::motion::test_clock() {
                    writer.frames += 1;
                    let line = json!({"record": "frame", "n": writer.frames, "clock_ms": crate::motion::now_ms()});
                    if let Err(error) = writer.write_line(&line) {
                        eprintln!("writing the control record: {error}");
                    }
                }
                writer.frame.flushed = true;
            },
        ))
        .priority(usize::MAX)
        .into_any_element()
    }

    /// Writes the line that names the colours the window applied: the theme's id, its appearance, the window tokens
    /// and the terminal's colours (the gates' `{"record": "theme", ...}`).
    pub fn theme(&self, line: serde_json::Value) {
        let Some(writer) = &self.0 else { return };
        if let Err(error) = writer.borrow_mut().write_line(&line) {
            eprintln!("writing the control record: {error}");
        }
    }

    /// Cached view `name` begins writing (its build, or its paint): what it writes from here to
    /// [`Self::slot_end`] is kept for the frames that reuse the view.
    pub fn slot_begin(&self, name: impl Into<SlotName>) {
        let Some(writer) = &self.0 else { return };
        let mut writer = writer.borrow_mut();
        let before = writer.frame.clone();
        let slot = writer.slots.entry(name.into()).or_default();
        slot.drawn = true;
        slot.before = Some(before);
    }

    /// As [`Self::slot_begin`] for a cached child view inside enclosing cached view `parent`.
    pub fn child_slot_begin(&self, parent: impl Into<SlotName>, name: impl Into<SlotName>) {
        let Some(writer) = &self.0 else { return };
        let mut writer = writer.borrow_mut();
        let before = writer.frame.clone();
        let slot = writer.slots.entry(name.into()).or_default();
        slot.parent = Some(parent.into());
        slot.drawn = true;
        slot.before = Some(before);
    }

    /// Ends a cached child view's build phase (which runs during gpui prepaint, after its parent's build ended and
    /// before its parent's paint starts) and merges its build-time writes up the enclosing parent chain.
    pub fn child_slot_build_end(&self, parent: impl Into<SlotName>, name: impl Into<SlotName>) {
        let Some(writer) = &self.0 else { return };
        let mut writer = writer.borrow_mut();
        let name = name.into();
        let written = {
            let Writer { frame, slots, .. } = &mut *writer;
            let Some(slot) = slots.get_mut(&name) else {
                return;
            };
            let Some(before) = slot.before.take() else {
                return;
            };
            let written = frame.written_since(&before);
            slot.written.add(&written, None);
            written
        };
        let mut ancestor = Some(parent.into());
        while let Some(parent_name) = ancestor {
            if let Some(parent_slot) = writer.slots.get_mut(&parent_name) {
                parent_slot.written.add(&written, None);
                ancestor = parent_slot.parent.clone();
            } else {
                break;
            }
        }
    }

    /// Cached view `name` has finished writing its build or its paint.
    pub fn slot_end(&self, name: impl Into<SlotName>) {
        let Some(writer) = &self.0 else { return };
        let mut writer = writer.borrow_mut();
        let name = name.into();
        // If this is a parent slot finishing paint, splice any reused children inside it first so the parent's
        // snapshot captures the complete frame (drawn + reused children in order).
        let mut reused_children: Vec<(usize, u64, SlotName)> = writer
            .slots
            .iter()
            .filter_map(|(child_name, slot)| {
                (slot.parent.as_ref() == Some(&name) && !slot.drawn)
                    .then(|| slot.at.map(|at| (at, slot.seq, child_name.clone())))
                    .flatten()
            })
            .collect();
        reused_children.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        for (at, _, child_name) in reused_children {
            let kept = {
                let Some(child) = writer.slots.get_mut(&child_name) else {
                    continue;
                };
                child.at = None;
                child.kept.clone()
            };
            writer.frame.add(&kept, Some(at));
        }
        let Writer { frame, slots, .. } = &mut *writer;
        let Some(slot) = slots.get_mut(&name) else {
            return;
        };
        if let Some(before) = slot.before.take() {
            let written = frame.written_since(&before);
            slot.written.add(&written, None);
        }
    }

    /// Placed right before cached view `name` in the window: where the view's controls go among the frame's.
    pub fn slot_marker(&self, name: impl Into<SlotName>) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let name = name.into();
        canvas(
            |_, _, _| (),
            move |_, (), _, _| {
                let mut writer = writer.borrow_mut();
                let at = writer.frame.controls.len();
                writer.marker_seq += 1;
                let seq = writer.marker_seq;
                let slot = writer.slots.entry(name.clone()).or_default();
                slot.at = Some(at);
                slot.seq = seq;
            },
        )
        .absolute()
        .into_any_element()
    }

    /// As [`Self::slot_marker`] for a cached child view inside enclosing cached view `parent`.
    pub fn child_slot_marker(
        &self,
        parent: impl Into<SlotName>,
        name: impl Into<SlotName>,
    ) -> AnyElement {
        let Some(writer) = self.0.clone() else {
            return gpui::Empty.into_any_element();
        };
        let parent = parent.into();
        let name = name.into();
        canvas(
            |_, _, _| (),
            move |_, (), _, _| {
                let mut writer = writer.borrow_mut();
                let at = writer.frame.controls.len();
                writer.marker_seq += 1;
                let seq = writer.marker_seq;
                let slot = writer.slots.entry(name.clone()).or_default();
                slot.parent = Some(parent.clone());
                slot.at = Some(at);
                slot.seq = seq;
            },
        )
        .absolute()
        .into_any_element()
    }

    /// Placed first and last in cached view `name`'s content: its paint begins and ends there.
    pub fn slot_paint_edge(&self, name: impl Into<SlotName>, begin: bool) -> AnyElement {
        let record = self.clone();
        if record.0.is_none() {
            return gpui::Empty.into_any_element();
        }
        let name = name.into();
        canvas(
            |_, _, _| (),
            move |_, (), _, _| {
                if begin {
                    record.slot_begin(name.clone());
                } else {
                    record.slot_end(name.clone());
                }
            },
        )
        .absolute()
        .into_any_element()
    }

    /// As [`Self::slot_paint_edge`] for a cached child view inside enclosing cached view `parent`.
    pub fn child_slot_paint_edge(
        &self,
        parent: impl Into<SlotName>,
        name: impl Into<SlotName>,
        begin: bool,
    ) -> AnyElement {
        let record = self.clone();
        if record.0.is_none() {
            return gpui::Empty.into_any_element();
        }
        let parent = parent.into();
        let name = name.into();
        canvas(
            |_, _, _| (),
            move |_, (), _, _| {
                if begin {
                    record.child_slot_begin(parent.clone(), name.clone());
                } else {
                    record.slot_end(name.clone());
                }
            },
        )
        .absolute()
        .into_any_element()
    }

    /// Under the cache check (`BOLTTY_CACHE_CHECK`): the frame being drawn would have reused cached view `name` but
    /// draws it anyway, and what it writes must be what the view kept, or a `stale-cache` line says what differs.
    pub fn slot_expect_same(&self, name: impl Into<SlotName>) {
        let Some(writer) = &self.0 else { return };
        writer
            .borrow_mut()
            .slots
            .entry(name.into())
            .or_default()
            .expect_same = true;
    }

    /// Writes an activation line. Nothing is written on press: a control fires on release or on a key.
    pub fn activate(&self, screen: &'static str, id: u32, label: &str, via: Via) {
        let Some(writer) = &self.0 else { return };
        let line = json!({"record": "activate", "screen": screen, "id": id, "label": label, "via": via.name()});
        if let Err(error) = writer.borrow_mut().write_line(&line) {
            eprintln!("writing the control record: {error}");
        }
    }

    /// A moving element drawn in this frame: its `motion` line's progress, done and animated from `sample`, plus
    /// `fields` (its drawn values). The line is written at the frame's end when any of them changed since the
    /// element's last line.
    pub fn motion(
        &self,
        name: &'static str,
        key: &str,
        sample: crate::motion::Sample,
        fields: serde_json::Map<String, Value>,
    ) {
        let Some(writer) = &self.0 else { return };
        let mut writer = writer.borrow_mut();
        let line = writer
            .frame
            .motions
            .entry((name, key.to_owned()))
            .or_default();
        line.insert("progress".into(), json!(sample.progress));
        line.insert("done".into(), json!(sample.done));
        line.insert("animated".into(), json!(sample.animated));
        line.extend(fields);
    }

    /// As [`ControlRecord::motion`] for a key several elements of a frame may share (control ids repeat across
    /// screens): the element whose `field` is largest keeps the line.
    pub fn motion_strongest(
        &self,
        name: &'static str,
        key: &str,
        field: &str,
        sample: crate::motion::Sample,
        fields: serde_json::Map<String, Value>,
    ) {
        let Some(writer) = &self.0 else { return };
        let stronger = {
            let writer = writer.borrow();
            let drawn = writer.frame.motions.get(&(name, key.to_owned()));
            let old = drawn
                .and_then(|line| line.get(field))
                .and_then(Value::as_f64);
            let new = fields.get(field).and_then(Value::as_f64);
            match (old, new) {
                (Some(old), Some(new)) => new > old,
                _ => true,
            }
        };
        if stronger {
            self.motion(name, key, sample, fields);
        }
    }

    /// As [`ControlRecord::motion`] for a key several elements of a frame share (a theme's card in both the dark and
    /// the light set): the element whose motion began last (`started`, in motion time) keeps the line, so the line
    /// follows the card the user just changed. On a tie the element drawn later keeps it.
    pub fn motion_latest(
        &self,
        name: &'static str,
        key: &str,
        started: f64,
        sample: crate::motion::Sample,
        fields: serde_json::Map<String, Value>,
    ) {
        let Some(writer) = &self.0 else { return };
        {
            let mut writer = writer.borrow_mut();
            let held = writer
                .frame
                .motion_starts
                .entry((name, key.to_owned()))
                .or_insert(started);
            if started < *held {
                return;
            }
            *held = started;
        }
        self.motion(name, key, sample, fields);
    }

    /// A drawn value of a moving element measured while painting (a knob's place): `field` in its `motion` line.
    pub fn motion_field(&self, name: &'static str, key: &str, field: &'static str, value: Value) {
        let Some(writer) = &self.0 else { return };
        writer
            .borrow_mut()
            .frame
            .motions
            .entry((name, key.to_owned()))
            .or_default()
            .insert(field.into(), value);
    }

    /// A measuring child that writes its box's top-left corner, in device px and not rounded, into the `x` and `y` of a
    /// moving element's `motion` line. Place it, absolute and full size, inside the element.
    pub fn motion_place(&self, name: &'static str, key: String) -> AnyElement {
        if self.0.is_none() {
            return gpui::Empty.into_any_element();
        }
        let record = self.clone();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let scale = window.scale_factor();
                        record.motion_field(
                            name,
                            &key,
                            "x",
                            json!(f32::from(bounds.origin.x) * scale),
                        );
                        record.motion_field(
                            name,
                            &key,
                            "y",
                            json!(f32::from(bounds.origin.y) * scale),
                        );
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// A measuring child that writes its box's left edge, in device px and not rounded, into `field` of a moving
    /// element's `motion` line. Place it, absolute and full size, inside the element.
    pub fn motion_left(&self, name: &'static str, key: String, field: &'static str) -> AnyElement {
        if self.0.is_none() {
            return gpui::Empty.into_any_element();
        }
        let record = self.clone();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let left = f32::from(bounds.origin.x) * window.scale_factor();
                        record.motion_field(name, &key, field, json!(left));
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

fn measure_control(
    writer: &Rc<RefCell<Writer>>,
    spec: ControlSpec,
    hitbox: &Hitbox,
    painted: DeviceBox,
    hit: DeviceBox,
    window: &mut Window,
) {
    let key = (spec.screen, spec.id);
    let hovered = hitbox.is_hovered(window);
    let focused = spec
        .focus
        .as_ref()
        .is_some_and(|handle| handle.is_focused(window));
    let keyboard = window.last_input_was_keyboard();
    let pressed = writer.borrow().pressed == Some(key);
    let state = control_state(
        spec.enabled,
        interaction(pressed && hovered, focused && keyboard, hovered),
    );
    {
        let mut inner = writer.borrow_mut();
        inner.screens.insert(spec.screen);
        inner.frame.controls.push(Entry {
            spec,
            painted,
            hit,
            state,
            focused,
        });
    }
    let (down, up) = (Rc::clone(writer), Rc::clone(writer));
    let hit_for_down = hitbox.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _: &mut App| {
        if phase == DispatchPhase::Bubble
            && event.button == MouseButton::Left
            && hit_for_down.is_hovered(window)
        {
            down.borrow_mut().pressed = Some(key);
            window.refresh();
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _: &mut App| {
        if phase == DispatchPhase::Bubble && up.borrow().pressed == Some(key) {
            up.borrow_mut().pressed = None;
            window.refresh();
        }
    });
}

/// What the pointer and keyboard are doing to a control, the strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interaction {
    Pressed,
    KeyboardFocus,
    Hover,
    Idle,
}

/// The interaction, in the order the rulebook's states table gives precedence: pressed, then keyboard focus, then
/// hover.
fn interaction(pressed: bool, keyboard_focus: bool, hovered: bool) -> Interaction {
    if pressed {
        Interaction::Pressed
    } else if keyboard_focus {
        Interaction::KeyboardFocus
    } else if hovered {
        Interaction::Hover
    } else {
        Interaction::Idle
    }
}

/// A control's state name: a disabled control is disabled whatever else happens to it.
fn control_state(enabled: bool, interaction: Interaction) -> &'static str {
    if !enabled {
        return "disabled";
    }
    match interaction {
        Interaction::Pressed => "pressed",
        Interaction::KeyboardFocus => "focus",
        Interaction::Hover => "hover",
        Interaction::Idle => "rest",
    }
}

fn opt_box(measured: Option<&DeviceBox>) -> Value {
    measured.map_or(Value::Null, |b| json!(b))
}

impl Writer {
    /// At the frame's end: a cached view drawn in this frame keeps what it wrote; one the frame reused (its marker was
    /// drawn, the view not) has what it kept added to the frame, and one not in the frame at all adds nothing. Under the cache check a view drawn where it would have been reused must have written
    /// what it kept.
    fn settle_slots(&mut self) {
        let mut stale = Vec::new();
        let Writer { frame, slots, .. } = self;
        let mut reused: Vec<(usize, u64, SlotName)> = Vec::new();
        for (name, slot) in slots.iter_mut() {
            if slot.drawn {
                if slot.expect_same {
                    let (kept, written) = (own_surfaces(&slot.kept), own_surfaces(&slot.written));
                    if written != kept {
                        stale.push(json!({"record": "stale-cache", "view": name.as_ref(),
                            "differs": differences(&kept, &written)}));
                    }
                }
                slot.kept = std::mem::take(&mut slot.written);
            } else if let Some(at) = slot.at {
                reused.push((at, slot.seq, name.clone()));
            }
        }
        reused.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        for (at, _, name) in reused {
            if let Some(slot) = slots.get(&name) {
                frame.add(&slot.kept, Some(at));
            }
        }
        for line in stale {
            if let Err(error) = self.write_line(&line) {
                eprintln!("writing the control record: {error}");
            }
        }
    }
}

/// The record with its surfaces numbered from 0 per name. A surface's number counts the ones drawn before it in the whole
/// window, so it changes when another view draws more or fewer, although this view's own drawing stays the same.
fn own_surfaces(frame: &Frame) -> Frame {
    let mut own = frame.clone();
    let mut next: BTreeMap<&'static str, u32> = BTreeMap::new();
    own.surfaces = std::mem::take(&mut own.surfaces)
        .into_iter()
        .map(|((name, _), drawn)| {
            let number = next.entry(name).or_default();
            *number += 1;
            ((name, *number - 1), drawn)
        })
        .collect();
    own
}

/// The parts of two records of one cached view that differ, for a `stale-cache` line: each control whose line differs
/// (kept, then drawn), each landmark field that differs (its old and new value), and the other parts by name.
fn differences(kept: &Frame, written: &Frame) -> Vec<String> {
    let mut parts = Vec::new();
    let line = |entry: &Entry| {
        format!(
            "{}:{}:{}:{}:{:?}",
            entry.spec.screen, entry.spec.id, entry.spec.label, entry.state, entry.hit
        )
    };
    let old: Vec<String> = kept.controls.iter().map(line).collect();
    let new: Vec<String> = written.controls.iter().map(line).collect();
    for (index, drawn) in new.iter().enumerate() {
        if old.get(index) != Some(drawn) {
            let was = old.get(index).map_or("none", String::as_str);
            parts.push(format!("control {was} -> {drawn}"));
        }
    }
    if old.len() > new.len() {
        parts.push(format!("{} controls fewer", old.len() - new.len()));
    }
    for ((name, index), fields) in &written.landmark_fields {
        let before = kept.landmark_fields.get(&(*name, *index));
        for (field, value) in fields {
            let was = before.and_then(|before| before.get(field));
            if was != Some(value) {
                let was = was.map_or_else(|| "none".to_owned(), Value::to_string);
                parts.push(format!("field {name} {index} {field}: {was} -> {value}"));
            }
        }
    }
    for ((name, index), drawn) in &written.landmarks {
        if kept.landmarks.get(&(*name, *index)) != Some(drawn) {
            parts.push(format!("landmark {name} {index}"));
        }
    }
    if kept.landmark_texts != written.landmark_texts {
        parts.push("landmark texts".into());
    }
    if kept.parts != written.parts {
        parts.push("parts".into());
    }
    for ((name, key), line) in &written.motions {
        if kept.motions.get(&(*name, key.clone())) != Some(line) {
            parts.push(format!("motion {name} {key}"));
        }
    }
    for (part, same, was, now) in [
        (
            "surfaces",
            kept.surfaces == written.surfaces,
            format!("{:?}", kept.surfaces),
            format!("{:?}", written.surfaces),
        ),
        (
            "popovers",
            kept.popovers == written.popovers,
            format!("{:?}", kept.popovers),
            format!("{:?}", written.popovers),
        ),
        (
            "bodies",
            kept.bodies == written.bodies,
            format!("{:?}", kept.bodies),
            format!("{:?}", written.bodies),
        ),
        (
            "screen fields",
            kept.screen_fields == written.screen_fields,
            format!("{:?}", kept.screen_fields),
            format!("{:?}", written.screen_fields),
        ),
    ] {
        if !same {
            parts.push(format!("{part}: {was} -> {now}"));
        }
    }
    parts
}

impl Writer {
    /// Writes surface or landmark `key` ("surface NAME INDEX", "landmark NAME INDEX") gone, with an empty box, unless
    /// its last line already says so.
    fn write_gone(&mut self, key: &str) -> io::Result<()> {
        let mut words = key.splitn(3, ' ');
        let (Some(record), Some(name), Some(index)) = (
            words.next(),
            words.next(),
            words.next().and_then(|n| n.parse::<u32>().ok()),
        ) else {
            return Ok(());
        };
        let line = if record == "landmark" {
            json!({"record": "landmark", "name": name, "index": index, "box": [0, 0, 0, 0]})
        } else {
            json!({"record": "surface", "name": name, "index": index, "radius": 0.0, "box": [0, 0, 0, 0]})
        };
        let text = line.to_string();
        if self.last.get(key) != Some(&text) {
            self.write_line(&line)?;
            self.last.insert(key.to_owned(), text);
        }
        Ok(())
    }

    /// Writes one line in a single write, so a gate reading the file never meets half of it.
    fn write_line(&mut self, line: &Value) -> io::Result<()> {
        let mut text = line.to_string();
        text.push('\n');
        self.out.write_all(text.as_bytes())?;
        self.out.flush()
    }

    /// Writes the frame's `motion` lines whose fields changed since each element's last line. The motion time
    /// (`clock_ms`) is not a change of its own: an element standing still is not written again.
    fn write_motions(&mut self) -> io::Result<()> {
        let clock = crate::motion::now_ms();
        let motions = std::mem::take(&mut self.frame.motions);
        for ((name, key), fields) in &motions {
            let mut line = json!({"record": "motion", "name": name, "key": key});
            for (field, value) in fields {
                line[field.as_str()] = value.clone();
            }
            let text = line.to_string();
            let last = format!("motion {name} {key}");
            if self.last.get(&last) != Some(&text) {
                line["clock_ms"] = json!(clock);
                self.write_line(&line)?;
                self.last.insert(last, text);
            }
        }
        self.frame.motions = motions;
        Ok(())
    }

    /// Writes the lines of the frame that differ from the last ones written: landmarks, then one line per screen.
    fn write_changes(&mut self) -> io::Result<()> {
        let landmarks: Vec<(String, Value)> = self
            .frame
            .landmarks
            .iter()
            .map(|((name, index), measured)| {
                let mut line =
                    json!({"record": "landmark", "name": name, "index": index, "box": measured});
                if let Some(text) = self.frame.landmark_texts.get(&(*name, *index)) {
                    line["text"] = json!(text);
                }
                if let Some(fields) = self.frame.landmark_fields.get(&(*name, *index)) {
                    for (key, value) in fields {
                        line[key.as_str()] = value.clone();
                    }
                }
                if let Some(window) = self.window {
                    line["window"] = json!(window);
                }
                (format!("landmark {name} {index}"), line)
            })
            .collect();
        let screens: Vec<(String, Value)> = self
            .screens
            .iter()
            .map(|screen| (format!("screen {screen}"), self.screen_line(screen)))
            .collect();
        // A surface drawn in the last frame and not in this one is written once more with an empty box.
        let mut surfaces: Vec<(String, Value)> = self
            .frame
            .surfaces
            .iter()
            .map(|((name, index), (measured, radius))| {
                let line = json!({"record": "surface", "name": name, "index": index, "radius": radius, "box": measured});
                (format!("surface {name} {index}"), line)
            })
            .collect();
        for key in self.last.keys().filter(|key| key.starts_with("surface ")) {
            if surfaces.iter().any(|(drawn, _)| drawn == key) || self.late_before.contains(key) {
                continue;
            }
            let mut words = key.splitn(3, ' ').skip(1);
            let (Some(name), Some(index)) = (
                words.next(),
                words.next().and_then(|n| n.parse::<u32>().ok()),
            ) else {
                continue;
            };
            let line = json!({"record": "surface", "name": name, "index": index, "radius": 0.0, "box": [0, 0, 0, 0]});
            surfaces.push((key.clone(), line));
        }
        // The frame's changed lines go out in one write: a gate that sees a landmark of this frame also sees the
        // frame's controls, never the last frame's (the screen lines come last and are the longest).
        let mut changed = String::new();
        for (key, line) in landmarks.into_iter().chain(surfaces).chain(screens) {
            let text = line.to_string();
            if self.last.get(&key) != Some(&text) {
                changed.push_str(&text);
                changed.push('\n');
                self.last.insert(key, text);
            }
        }
        if changed.is_empty() {
            return Ok(());
        }
        self.out.write_all(changed.as_bytes())?;
        self.out.flush()
    }

    /// The screen line: its controls in the frame, the focused control's id, and its popover's place when one is
    /// open.
    fn screen_line(&self, screen: &'static str) -> Value {
        let frame = &self.frame;
        let controls: Vec<Value> = frame
            .controls
            .iter()
            .filter(|entry| entry.spec.screen == screen)
            .map(|entry| {
                let spec = &entry.spec;
                let mut line = json!({
                    "id": spec.id, "kind": spec.kind, "label": spec.label, "box": entry.painted,
                    "hit": entry.hit, "state": entry.state, "enabled": spec.enabled, "tab": spec.enabled,
                    "group": spec.group, "axis": spec.axis, "checked": spec.checked, "primary": spec.primary,
                    "label_box": opt_box(frame.parts.get(&(screen, spec.id, Part::Label))),
                    "icon": opt_box(frame.parts.get(&(screen, spec.id, Part::Icon))),
                    "radius": spec.radius,
                });
                if let Some(text) = &spec.field_text {
                    line["field_text"] = json!(text);
                    // Where a field's caret is drawn, in device px, while it is typed in.
                    if let Some(caret) = frame.parts.get(&(screen, spec.id, Part::Named("field_caret_box"))) {
                        line["field_caret_x"] = json!(caret[0]);
                    }
                }
                line["cursor"] = json!(spec.cursor);
                if let Some(tooltip) = &spec.tooltip {
                    line["tooltip"] = json!(tooltip);
                }
                if let Some(keys) = &spec.keys {
                    line["keys"] = json!(keys);
                }
                if let Some(detail) = &spec.detail {
                    line["detail"] = json!(detail);
                }
                if let Some([value, min, max]) = spec.slider {
                    line["value"] = json!(value);
                    line["min"] = json!(min);
                    line["max"] = json!(max);
                }
                if let Some(saved) = spec.saved {
                    line["saved"] = json!(saved);
                    line["check"] = frame
                        .parts
                        .get(&(screen, spec.id, Part::Check))
                        .map_or_else(|| json!([0, 0, 0, 0]), |check| json!(check));
                }
                if let Some(body) = frame.bodies.get(screen) {
                    line["visible"] = json!(!spec.scrolls || inside(entry.painted, *body));
                }
                for (key, value) in &spec.extra {
                    line[key.as_str()] = value.clone();
                }
                if let Some(fields) = &spec.fields {
                    for (name, value) in fields {
                        line[name.as_str()] = value.clone();
                    }
                    let named = (screen, spec.id, Part::Named(""))..=(screen, spec.id, Part::Named("\u{10ffff}"));
                    for ((_, _, part), measured) in frame.parts.range(named) {
                        if let Part::Named(name) = part {
                            line[*name] = json!(measured);
                        }
                    }
                }
                line
            })
            .collect();
        let focus = frame
            .controls
            .iter()
            .find(|entry| entry.spec.screen == screen && entry.focused)
            .map(|entry| entry.spec.id);
        let mut line = json!({
            "record": "screen", "screen": screen, "scale": frame.scale, "focus": focus,
            "keyboard": frame.keyboard, "popover": frame.popovers.get(screen).cloned().unwrap_or(Value::Null),
            "controls": controls,
        });
        if let Some(fields) = frame.screen_fields.get(screen) {
            for (key, value) in fields {
                line[key.as_str()] = value.clone();
            }
        }
        if screen == "main-window" {
            line["fonts_loaded"] = json!(crate::fonts::loaded());
        }
        line
    }
}

/// Whether a box lies wholly inside another.
fn inside(inner: DeviceBox, outer: DeviceBox) -> bool {
    inner[0] >= outer[0]
        && inner[1] >= outer[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fault asked for by a name the table does not have would never be planted, and its gate run would prove nothing.
    #[test]
    fn every_fault_asked_for_by_name_is_in_the_table() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut asked = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for call in text.split(".is(").skip(1) {
                let Some(rest) = call.trim_start().strip_prefix('"') else { continue };
                let Some((name, after)) = rest.split_once('"') else { continue };
                let plain = name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
                if !plain || !after.trim_start().starts_with(')') {
                    continue;
                }
                asked += 1;
                assert!(Faults::from_name(name) != Faults::None, "{name} ({}) is not in Faults::from_name", file.display());
            }
        }
        assert!(asked > 300, "only {asked} names were found: the test no longer sees the calls");
    }

    /// A shared buffer the record writes into, so a test can read what was written.
    #[derive(Clone, Default)]
    struct Sink(Rc<RefCell<Vec<u8>>>);

    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Sink {
        fn lines(&self) -> Vec<Value> {
            let text = String::from_utf8(self.0.borrow().clone()).expect("the record is UTF-8");
            text.lines()
                .map(|line| serde_json::from_str(line).expect("each line is JSON"))
                .collect()
        }
    }

    /// The fake control of the spec: its logical bounds are whole device pixels over 1.5.
    fn fake_control_logical() -> [f32; 4] {
        [100.0 / 1.5, 20.0 / 1.5, 30.0 / 1.5, 28.0 / 1.5]
    }

    #[test]
    fn a_box_at_scale_one_and_a_half_records_whole_device_pixels() {
        let painted = device_box(fake_control_logical(), 1.5);
        assert_eq!(painted, [100, 20, 30, 28]);
        assert_eq!(Faults::default().hit(painted), [100, 20, 30, 28]);
    }

    #[test]
    fn the_hit_larger_fault_grows_the_hit_box_four_pixels_each_way() {
        let painted = device_box(fake_control_logical(), 1.5);
        let faults = Faults::from_name("hit-larger");
        assert_eq!(faults.hit(painted), [96, 16, 38, 36]);
        assert!(faults.hit_larger());
        assert!(!faults.press_fires());
    }

    #[test]
    fn rounding_follows_painting_for_half_pixels_and_never_goes_negative() {
        assert_eq!(device_box([0.25, 0.25, 0.5, 0.5], 2.0), [0, 0, 1, 1]);
        assert_eq!(device_box([10.5, 10.5, 1.0, 1.0], 1.0), [10, 10, 1, 1]);
        assert_eq!(device_box([5.0, 5.0, -3.0, -3.0], 1.0), [5, 5, 0, 0]);
    }

    #[test]
    fn the_other_faults_are_named_and_unknown_names_plant_nothing() {
        assert!(Faults::from_name("press-fires").press_fires());
        assert!(Faults::from_name("border-2px").border_two_pixels());
        assert!(Faults::from_name("popover-over-opener").popover_over_opener());
        assert!(Faults::from_name("esc-loses-focus").esc_loses_focus());
        let skipping = Faults::from_name("tab-skip");
        assert!(skipping.tab_skip(2) && !skipping.tab_skip(1));
        assert_eq!(Faults::from_name("nonsense"), Faults::default());
    }

    #[test]
    fn with_no_path_nothing_is_written_and_every_call_is_inert() {
        let record = ControlRecord::from_path(None).expect("no path is not an error");
        assert!(!record.enabled());
        record.begin_frame();
        record.activate("main-window", 1, "Files", Via::Release);
        assert_eq!(record.faults(), Faults::default());
    }

    #[test]
    fn a_state_is_chosen_in_the_order_of_the_states_table() {
        assert_eq!(
            control_state(false, interaction(true, true, true)),
            "disabled"
        );
        assert_eq!(
            control_state(true, interaction(true, true, true)),
            "pressed"
        );
        assert_eq!(control_state(true, interaction(false, true, true)), "focus");
        assert_eq!(
            control_state(true, interaction(false, false, true)),
            "hover"
        );
        assert_eq!(
            control_state(true, interaction(false, false, false)),
            "rest"
        );
    }

    fn record_into(sink: &Sink) -> ControlRecord {
        ControlRecord::to_writer(Box::new(sink.clone()))
    }

    fn spec(id: u32, label: &str) -> ControlSpec {
        ControlSpec {
            screen: "main-window",
            id,
            kind: "button",
            label: label.to_owned(),
            enabled: true,
            group: None,
            axis: None,
            checked: None,
            primary: false,
            focus: None,
            field_text: None,
            keys: None,
            detail: None,
            slider: None,
            scrolls: false,
            cursor: "pointer",
            tooltip: None,
            saved: None,
            radius: 8.0,
            shrinks: false,
            extra: serde_json::Map::new(),
            fields: None,
        }
    }

    fn fill(record: &ControlRecord, hit: DeviceBox) {
        let writer = record.0.as_ref().expect("the record is on");
        let mut writer = writer.borrow_mut();
        writer.frame = Frame {
            scale: 1.5,
            keyboard: false,
            ..Frame::default()
        };
        writer.screens.insert("main-window");
        let painted = device_box(fake_control_logical(), 1.5);
        writer.frame.controls.push(Entry {
            spec: spec(7, "Files"),
            painted,
            hit,
            state: "rest",
            focused: false,
        });
        writer
            .frame
            .parts
            .insert(("main-window", 7, Part::Label), [110, 20, 10, 28]);
        writer
            .frame
            .landmarks
            .insert(("title-bar", 0), [0, 0, 1800, 60]);
    }

    #[test]
    fn a_frame_is_written_as_the_record_format_says_and_only_when_it_changed() {
        let sink = Sink::default();
        let record = record_into(&sink);
        fill(&record, [100, 20, 30, 28]);
        let writer = record.0.as_ref().expect("the record is on");
        writer
            .borrow_mut()
            .write_changes()
            .expect("writing to memory");
        writer
            .borrow_mut()
            .write_changes()
            .expect("writing to memory");
        let lines = sink.lines();
        assert_eq!(
            lines.len(),
            2,
            "one landmark and one screen line, the repeat writes nothing: {lines:?}"
        );
        assert_eq!(
            lines[0],
            json!({"record": "landmark", "name": "title-bar", "index": 0, "box": [0, 0, 1800, 60]})
        );
        assert_eq!(lines[1]["record"], "screen");
        assert_eq!(lines[1]["scale"], 1.5);
        let control = &lines[1]["controls"][0];
        assert_eq!(control["box"], json!([100, 20, 30, 28]));
        assert_eq!(control["hit"], json!([100, 20, 30, 28]));
        assert_eq!(control["label_box"], json!([110, 20, 10, 28]));
        assert_eq!(control["icon"], Value::Null);
        assert_eq!(control["state"], "rest");
        fill(&record, [96, 16, 38, 36]);
        writer
            .borrow_mut()
            .write_changes()
            .expect("writing to memory");
        assert_eq!(sink.lines().len(), 3, "a changed hit box is written again");
    }

    #[test]
    fn a_settings_line_carries_its_page_scroll_slider_and_what_is_in_view() {
        let sink = Sink::default();
        let record = record_into(&sink);
        let writer = record.0.as_ref().expect("the record is on");
        {
            let mut writer = writer.borrow_mut();
            writer.frame.scale = 1.0;
            writer.screens.insert("settings");
            // The body from y 44 to 600; a header control above it, a slider inside it, a switch below it.
            writer.frame.bodies.insert("settings", [0, 44, 704, 556]);
            let mut fields = serde_json::Map::new();
            fields.insert("page".into(), json!("Appearance"));
            writer.frame.screen_fields.insert("settings", fields);
            for (id, kind, painted, scrolls, slider) in [
                (10, "segment", [32, 10, 66, 24], false, None),
                (
                    205,
                    "slider",
                    [500, 300, 160, 24],
                    true,
                    Some([0.8, 0.5, 1.0]),
                ),
                (206, "switch", [620, 590, 40, 24], true, None),
            ] {
                let mut line = spec(id, "Row");
                line.screen = "settings";
                line.kind = kind;
                line.scrolls = scrolls;
                line.slider = slider;
                writer.frame.controls.push(Entry {
                    spec: line,
                    painted,
                    hit: painted,
                    state: "rest",
                    focused: false,
                });
            }
        }
        writer
            .borrow_mut()
            .write_changes()
            .expect("writing to memory");
        let lines = sink.lines();
        let line = lines
            .iter()
            .find(|line| line["screen"] == "settings")
            .expect("a settings line");
        assert_eq!(line["page"], "Appearance");
        let controls = line["controls"].as_array().expect("a list of controls");
        let visible: Vec<&Value> = controls.iter().map(|c| &c["visible"]).collect();
        assert_eq!(visible, [&json!(true), &json!(true), &json!(false)]);
        assert_eq!(
            (
                &controls[1]["value"],
                &controls[1]["min"],
                &controls[1]["max"]
            ),
            (&json!(0.8), &json!(0.5), &json!(1.0))
        );
        assert_eq!(controls[0].get("value"), None);
    }

    #[test]
    fn an_activation_line_names_the_screen_control_and_way() {
        let sink = Sink::default();
        let record = record_into(&sink);
        record.activate("main-window", 7, "Files", Via::Key);
        assert_eq!(
            sink.lines(),
            vec![
                json!({"record": "activate", "screen": "main-window", "id": 7, "label": "Files", "via": "key"})
            ]
        );
    }
}
