//! Focus-safe keyboard shortcut dispatcher (yields whenever `ctx.wants_keyboard_input()` is true).
//! Aligned with DaVinci Resolve muscle memory (`J`/`K`/`L` shuttle, `N` snap, `Shift+Z` fit toggle,
//! `=`/`-` zoom) alongside standard desktop shortcuts.

use egui::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    TogglePlay,
    ShuttleSlower,
    ShuttlePause,
    ShuttleFaster,
    SpeedDown,
    SpeedUp,
    SpeedReset,
    ToggleMute,
    StepBackward,
    StepForward,
    StepBackward5,
    StepForward5,
    ToggleTrimFocus,
    FlipTrimSide,
    PlayAroundCut,
    SeekRelative(i32),
    JumpStart,
    JumpEnd,
    PrevKeyframe,
    NextKeyframe,
    PrevBoundary,
    NextBoundary,
    MarkIn,
    MarkOut,
    PinInToPlayhead,
    PinOutToPlayhead,
    CancelIn,
    SplitAtPlayhead,
    MergeSelected,
    DeleteSelected,
    RenameSelected,
    SelectPrevSegment,
    SelectNextSegment,
    ToggleCutMode,
    PlaySelectedSegment,
    PreviewAll,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ZoomToggleFit,
    Undo,
    Redo,
    OpenFile,
    SaveProject,
    SaveProjectAs,
    OpenExport,
    OpenPreferences,
    OpenShortcuts,
    QuitApp,
    QuickSnapshot,
    ToggleSidebar,
    ToggleSnap,
    SelectAll,
    ToggleSelectedExport,
}

/// Poll keyboard input and return a single editing action if no text input holds keyboard focus.
pub fn poll_shortcuts(ctx: &egui::Context) -> Option<ShortcutAction> {
    if ctx.wants_keyboard_input() {
        if ctx.input(|i| i.key_pressed(Key::Escape))
            && let Some(focused_id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(focused_id));
        }
        return None;
    }

    ctx.input(|i| {
        let ctrl = i.modifiers.command || i.modifiers.ctrl;
        let shift = i.modifiers.shift;
        let alt = i.modifiers.alt;

        if ctrl && i.key_pressed(Key::Z) {
            return Some(if shift {
                ShortcutAction::Redo
            } else {
                ShortcutAction::Undo
            });
        }
        if ctrl && i.key_pressed(Key::Y) {
            return Some(ShortcutAction::Redo);
        }
        if ctrl && i.key_pressed(Key::O) {
            return Some(ShortcutAction::OpenFile);
        }
        if ctrl && i.key_pressed(Key::S) {
            return Some(if shift {
                ShortcutAction::SaveProjectAs
            } else {
                ShortcutAction::SaveProject
            });
        }
        if ctrl && i.key_pressed(Key::E) {
            return Some(ShortcutAction::OpenExport);
        }
        if ctrl && i.key_pressed(Key::A) {
            return Some(ShortcutAction::SelectAll);
        }
        if ctrl && i.key_pressed(Key::B) {
            return Some(ShortcutAction::ToggleSidebar);
        }
        if ctrl && i.key_pressed(Key::Comma) {
            return Some(ShortcutAction::OpenPreferences);
        }
        if ctrl && i.key_pressed(Key::Q) {
            return Some(ShortcutAction::QuitApp);
        }
        if ctrl && i.key_pressed(Key::ArrowLeft) {
            return Some(ShortcutAction::PrevBoundary);
        }
        if ctrl && i.key_pressed(Key::ArrowRight) {
            return Some(ShortcutAction::NextBoundary);
        }
        if ctrl && i.key_pressed(Key::Enter) {
            return Some(ShortcutAction::PreviewAll);
        }
        if ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
            return Some(ShortcutAction::ZoomIn);
        }
        if ctrl && i.key_pressed(Key::Minus) {
            return Some(ShortcutAction::ZoomOut);
        }
        if ctrl && i.key_pressed(Key::Num0) {
            return Some(ShortcutAction::ZoomReset);
        }

        if alt && i.key_pressed(Key::ArrowLeft) {
            return Some(ShortcutAction::PrevKeyframe);
        }
        if alt && i.key_pressed(Key::ArrowRight) {
            return Some(ShortcutAction::NextKeyframe);
        }
        if alt && i.key_pressed(Key::ArrowUp) {
            return Some(ShortcutAction::SelectPrevSegment);
        }
        if alt && i.key_pressed(Key::ArrowDown) {
            return Some(ShortcutAction::SelectNextSegment);
        }

        if ctrl || alt {
            return None;
        }

        // Shift-modified single-key shortcuts
        if shift && i.key_pressed(Key::Z) {
            return Some(ShortcutAction::ZoomToggleFit);
        }
        if shift && i.key_pressed(Key::M) {
            return Some(ShortcutAction::ToggleMute);
        }
        if shift && i.key_pressed(Key::I) {
            return Some(ShortcutAction::PinInToPlayhead);
        }
        if shift && i.key_pressed(Key::O) {
            return Some(ShortcutAction::PinOutToPlayhead);
        }
        if shift && i.key_pressed(Key::K) {
            return Some(ShortcutAction::PlayAroundCut);
        }
        if shift && i.key_pressed(Key::Comma) {
            return Some(ShortcutAction::StepBackward5);
        }
        if shift && i.key_pressed(Key::Period) {
            return Some(ShortcutAction::StepForward5);
        }
        if shift && i.key_pressed(Key::ArrowLeft) {
            return Some(ShortcutAction::SeekRelative(-1));
        }
        if shift && i.key_pressed(Key::ArrowRight) {
            return Some(ShortcutAction::SeekRelative(1));
        }
        if (shift && i.key_pressed(Key::Slash)) || i.key_pressed(Key::Questionmark) {
            return Some(ShortcutAction::OpenShortcuts);
        }

        // Unmodified shortcuts
        if i.key_pressed(Key::F1) {
            return Some(ShortcutAction::OpenShortcuts);
        }
        if i.key_pressed(Key::F2) {
            return Some(ShortcutAction::RenameSelected);
        }
        if i.key_pressed(Key::F5) {
            return Some(ShortcutAction::PreviewAll);
        }
        if i.key_pressed(Key::F12) {
            return Some(ShortcutAction::QuickSnapshot);
        }
        if i.key_pressed(Key::Space) {
            return Some(ShortcutAction::TogglePlay);
        }
        if i.key_pressed(Key::J) {
            return Some(ShortcutAction::ShuttleSlower);
        }
        if i.key_pressed(Key::K) {
            return Some(ShortcutAction::ShuttlePause);
        }
        if i.key_pressed(Key::L) {
            return Some(ShortcutAction::ShuttleFaster);
        }
        if i.key_pressed(Key::OpenBracket) {
            return Some(ShortcutAction::SpeedDown);
        }
        if i.key_pressed(Key::CloseBracket) {
            return Some(ShortcutAction::SpeedUp);
        }
        if i.key_pressed(Key::Backslash) {
            return Some(ShortcutAction::SpeedReset);
        }
        if i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus) {
            return Some(ShortcutAction::ZoomIn);
        }
        if i.key_pressed(Key::Minus) {
            return Some(ShortcutAction::ZoomOut);
        }
        if i.key_pressed(Key::Comma) {
            return Some(ShortcutAction::StepBackward);
        }
        if i.key_pressed(Key::Period) {
            return Some(ShortcutAction::StepForward);
        }
        if i.key_pressed(Key::ArrowLeft) {
            return Some(ShortcutAction::SeekRelative(-5));
        }
        if i.key_pressed(Key::ArrowRight) {
            return Some(ShortcutAction::SeekRelative(5));
        }
        if i.key_pressed(Key::ArrowUp) {
            return Some(ShortcutAction::SeekRelative(60));
        }
        if i.key_pressed(Key::ArrowDown) {
            return Some(ShortcutAction::SeekRelative(-60));
        }
        if i.key_pressed(Key::Home) {
            return Some(ShortcutAction::JumpStart);
        }
        if i.key_pressed(Key::End) {
            return Some(ShortcutAction::JumpEnd);
        }
        if i.key_pressed(Key::I) {
            return Some(ShortcutAction::MarkIn);
        }
        if i.key_pressed(Key::O) {
            return Some(ShortcutAction::MarkOut);
        }
        if i.key_pressed(Key::Escape) {
            return Some(ShortcutAction::CancelIn);
        }
        if i.key_pressed(Key::S) {
            return Some(ShortcutAction::SplitAtPlayhead);
        }
        if i.key_pressed(Key::M) {
            return Some(ShortcutAction::MergeSelected);
        }
        if i.key_pressed(Key::N) {
            return Some(ShortcutAction::ToggleSnap);
        }
        if i.key_pressed(Key::C) {
            return Some(ShortcutAction::ToggleCutMode);
        }
        if i.key_pressed(Key::T) {
            return Some(ShortcutAction::ToggleTrimFocus);
        }
        if i.key_pressed(Key::U) {
            return Some(ShortcutAction::FlipTrimSide);
        }
        if i.key_pressed(Key::X) {
            return Some(ShortcutAction::ToggleSelectedExport);
        }
        if i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace) {
            return Some(ShortcutAction::DeleteSelected);
        }
        if i.key_pressed(Key::Enter) {
            return Some(ShortcutAction::PlaySelectedSegment);
        }
        None
    })
}
