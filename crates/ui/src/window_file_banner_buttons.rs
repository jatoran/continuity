//! Clickable action buttons and geometry for the file banner.
//!
//! The conflict banner (`reload / keep mine / show diff`) is a decision
//! surface, so its actions are real buttons the user can click — not just
//! text. The geometry lives here and is shared by both the paint path
//! ([`crate::Window::file_banner_overlay`]) and the mouse hit-test
//! ([`Window::try_file_banner_left_down`]) so the painted rects and the
//! clickable rects can never drift apart.
//!
//! Every banner that stays until dismissed has buttons: a decision banner
//! shows its choices, and a failure or notice shows `Copy` and `Dismiss`.
//! Banners that expire by themselves ("Saved …") render as a plain field.
//!
//! Thread ownership: UI thread of one window.

use continuity_render::{ListRow, Rect as DrawRect, Rgba}; // alias: `Rect` collides with `crate::pane_layout::Rect`

use crate::pane_layout::metrics::TAB_STRIP_HEIGHT_DIP;
use crate::window::Window;
use crate::window_file::FileBanner;
use crate::window_file_banner_text::wrap_banner_text;

const RIBBON_GAP_DIP: f32 = 6.0;
const PANEL_LEFT_DIP: f32 = 12.0;
const FIELD_INSET_X_DIP: f32 = 12.0;
pub(crate) const FIELD_HEIGHT_DIP: f32 = 26.0;
const FIELD_PAD_TOP_DIP: f32 = 8.0;
const FIELD_PAD_BOTTOM_DIP: f32 = 8.0;
const BUTTON_GAP_TOP_DIP: f32 = 6.0;
const BUTTON_HEIGHT_DIP: f32 = 24.0;
const BUTTON_PAD_BOTTOM_DIP: f32 = 8.0;
const BUTTON_INTER_GAP_DIP: f32 = 8.0;
/// `Copy` / `Dismiss` stay compact instead of splitting the full width.
const MESSAGE_BUTTON_MAX_WIDTH_DIP: f32 = 120.0;
/// Horizontal and vertical text inset the overlay painter applies in a field.
const FIELD_TEXT_INSET_X_DIP: f32 = 8.0;
const FIELD_TEXT_INSET_Y_DIP: f32 = 4.0;
/// Widest glyph advance of the monospace fonts the editor ships with or
/// recommends, as a fraction of font size. Erring wide wraps a little early
/// rather than clipping.
const CHAR_WIDTH_PER_FONT_SIZE: f32 = 0.62;
const LINE_HEIGHT_PER_FONT_SIZE: f32 = 1.4;

/// Which conflict action a button invokes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BannerAction {
    Reload,
    KeepMine,
    ShowDiff,
    InitializeVault,
    UpdateInstall,
    UpdateReleaseNotes,
    UpdateSkip,
    CopyMessage,
    Dismiss,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BannerButtonsKind {
    None,
    Conflict,
    InitializeVault,
    /// In-app update offer (`window_updates.rs`).
    Update,
    /// Sticky failure or notice: copy the text, or dismiss it.
    Message {
        /// The text was just copied; the button says so.
        is_copied: bool,
    },
}

impl BannerButtonsKind {
    fn for_banner(banner: &FileBanner) -> Self {
        if banner.pending.is_some() {
            Self::Conflict
        } else if banner.vault_initialization.is_some() {
            Self::InitializeVault
        } else if banner.update_offer.is_some() {
            Self::Update
        } else if banner.has_deadline() {
            Self::None
        } else {
            Self::Message {
                is_copied: banner.is_copied,
            }
        }
    }
}

/// One clickable conflict-banner button in DIP coordinates.
pub(crate) struct BannerButton {
    pub rect: DrawRect,
    pub label: &'static str,
    pub action: BannerAction,
}

/// Resolved banner geometry shared by paint and hit-test.
pub(crate) struct BannerGeometry {
    pub panel_rect: DrawRect,
    pub field_rect: DrawRect,
    /// Empty for banners that expire by themselves.
    pub buttons: Vec<BannerButton>,
}

impl Window {
    /// Wrap `banner`'s text to the panel for a client `width` and size the
    /// panel, field, and buttons around it. Paint and hit-test both call
    /// this, so they agree on where every button is.
    pub(crate) fn banner_layout(
        &self,
        width: f32,
        banner: &FileBanner,
    ) -> (BannerGeometry, String) {
        let font_size = self.scaled_font_size() / self.surface.view.font_size_scale.max(0.01);
        let text_width = banner_field_width(width) - 2.0 * FIELD_TEXT_INSET_X_DIP;
        let max_chars = (text_width / (font_size * CHAR_WIDTH_PER_FONT_SIZE)).floor() as usize;
        let lines = wrap_banner_text(banner.text(), max_chars);
        let text_height = lines.len() as f32 * font_size * LINE_HEIGHT_PER_FONT_SIZE;
        let geometry = compute_banner_geometry(
            width,
            BannerButtonsKind::for_banner(banner),
            text_height + 2.0 * FIELD_TEXT_INSET_Y_DIP,
        );
        (geometry, lines.join("\n"))
    }

    /// Try to consume a left click at `(x, y)` (client DIP) as a banner
    /// button press. Returns `true` when a button was hit and its
    /// command dispatched.
    pub(crate) fn try_file_banner_left_down(&mut self, x: i32, y: i32) -> bool {
        let Some(banner) = self.file_banner.as_ref() else {
            return false;
        };
        let (geo, _) = self.banner_layout(self.client_width_dip(), banner);
        let (px, py) = (x as f32, y as f32);
        let Some(action) = geo
            .buttons
            .iter()
            .find(|b| rect_contains(&b.rect, px, py))
            .map(|b| b.action)
        else {
            return false;
        };
        let _ = match action {
            BannerAction::Reload => self.file_reload_external_impl(),
            BannerAction::KeepMine => self.file_keep_mine_impl(),
            BannerAction::ShowDiff => self.file_show_diff_impl(),
            BannerAction::InitializeVault => self.initialize_current_folder_as_vault(),
            BannerAction::UpdateInstall => {
                self.apply_update_banner_action(crate::window_updates::UpdateBannerAction::Install);
                Ok(())
            }
            BannerAction::UpdateReleaseNotes => {
                self.apply_update_banner_action(
                    crate::window_updates::UpdateBannerAction::ReleaseNotes,
                );
                Ok(())
            }
            BannerAction::UpdateSkip => {
                self.apply_update_banner_action(crate::window_updates::UpdateBannerAction::Skip);
                Ok(())
            }
            BannerAction::CopyMessage => self.copy_banner_message(),
            BannerAction::Dismiss => {
                self.file_banner = None;
                Ok(())
            }
        };
        crate::window_helpers::invalidate_hwnd(self.hwnd);
        true
    }

    /// Put the banner's full, unwrapped text on the clipboard.
    fn copy_banner_message(&mut self) -> Result<(), continuity_command::Error> {
        let Some(text) = self.file_banner.as_ref().map(|b| b.text().to_string()) else {
            return Ok(());
        };
        self.put_clipboard_text(&text)?;
        if let Some(banner) = self.file_banner.as_mut() {
            banner.is_copied = true;
        }
        Ok(())
    }
}

fn banner_panel_width(width: f32) -> f32 {
    (width - 2.0 * PANEL_LEFT_DIP).clamp(240.0, 760.0)
}

fn banner_field_width(width: f32) -> f32 {
    (banner_panel_width(width) - 2.0 * FIELD_INSET_X_DIP).clamp(200.0, 736.0)
}

/// Resolve banner geometry from the client `width` and the height the
/// wrapped message needs. Free function so the
/// layout is unit-testable without constructing a [`Window`] (which would
/// spawn a real Win32 surface).
pub(crate) fn compute_banner_geometry(
    width: f32,
    kind: BannerButtonsKind,
    message_height: f32,
) -> BannerGeometry {
    let field_height = message_height.max(FIELD_HEIGHT_DIP);
    let panel_top = TAB_STRIP_HEIGHT_DIP + RIBBON_GAP_DIP;
    let panel_width = banner_panel_width(width);
    let field_left = PANEL_LEFT_DIP + FIELD_INSET_X_DIP;
    let field_width = banner_field_width(width);
    let field_top = panel_top + FIELD_PAD_TOP_DIP;

    let panel_height = if kind != BannerButtonsKind::None {
        FIELD_PAD_TOP_DIP
            + field_height
            + BUTTON_GAP_TOP_DIP
            + BUTTON_HEIGHT_DIP
            + BUTTON_PAD_BOTTOM_DIP
    } else {
        FIELD_PAD_TOP_DIP + field_height + FIELD_PAD_BOTTOM_DIP
    };

    let buttons = if kind != BannerButtonsKind::None {
        let buttons_top = field_top + field_height + BUTTON_GAP_TOP_DIP;
        let labels: &[(&str, BannerAction)] = match kind {
            BannerButtonsKind::Conflict => &[
                ("Reload", BannerAction::Reload),
                ("Keep mine", BannerAction::KeepMine),
                ("Show diff", BannerAction::ShowDiff),
            ],
            BannerButtonsKind::InitializeVault => {
                &[("Initialize vault", BannerAction::InitializeVault)]
            }
            BannerButtonsKind::Update => &[
                ("Update now", BannerAction::UpdateInstall),
                ("Release notes", BannerAction::UpdateReleaseNotes),
                ("Skip this version", BannerAction::UpdateSkip),
            ],
            BannerButtonsKind::Message { is_copied: false } => &[
                ("Copy", BannerAction::CopyMessage),
                ("Dismiss", BannerAction::Dismiss),
            ],
            BannerButtonsKind::Message { is_copied: true } => &[
                ("Copied", BannerAction::CopyMessage),
                ("Dismiss", BannerAction::Dismiss),
            ],
            BannerButtonsKind::None => &[],
        };
        let gap_count = labels.len().saturating_sub(1) as f32;
        let shared_width =
            (field_width - gap_count * BUTTON_INTER_GAP_DIP) / labels.len().max(1) as f32;
        let button_width = if matches!(kind, BannerButtonsKind::Message { .. }) {
            shared_width.min(MESSAGE_BUTTON_MAX_WIDTH_DIP)
        } else {
            shared_width
        };
        labels
            .iter()
            .enumerate()
            .map(|(i, (label, action))| {
                let x = field_left + (i as f32) * (button_width + BUTTON_INTER_GAP_DIP);
                BannerButton {
                    rect: DrawRect::new(x, buttons_top, button_width, BUTTON_HEIGHT_DIP),
                    label,
                    action: *action,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    BannerGeometry {
        panel_rect: DrawRect::new(PANEL_LEFT_DIP, panel_top, panel_width, panel_height),
        field_rect: DrawRect::new(field_left, field_top, field_width, field_height),
        buttons,
    }
}

/// Build the painted [`ListRow`] for one conflict-banner button.
pub(crate) fn banner_button_row(button: &BannerButton) -> ListRow {
    ListRow {
        rect: button.rect,
        primary_text: button.label.to_string(),
        secondary_text: None,
        keybinding: None,
        fg: Rgba {
            r: 0.96,
            g: 0.97,
            b: 1.0,
            a: 1.0,
        },
        secondary_fg: Rgba::TRANSPARENT,
        // A slightly raised fill so each action reads as a button against
        // the darker banner panel.
        bg: Some(Rgba {
            r: 0.22,
            g: 0.25,
            b: 0.30,
            a: 1.0,
        }),
        disabled: false,
    }
}

fn rect_contains(rect: &DrawRect, px: f32, py: f32) -> bool {
    px >= rect.x && px <= rect.x + rect.w && py >= rect.y && py <= rect.y + rect.h
}

#[cfg(test)]
mod tests {
    use super::{compute_banner_geometry, rect_contains, BannerAction, BannerButtonsKind};

    #[test]
    fn info_banner_has_no_buttons() {
        let geo = compute_banner_geometry(1200.0, BannerButtonsKind::None, 26.0);
        assert!(geo.buttons.is_empty());
    }

    #[test]
    fn conflict_banner_lays_out_three_ordered_buttons() {
        let geo = compute_banner_geometry(1200.0, BannerButtonsKind::Conflict, 26.0);
        assert_eq!(geo.buttons.len(), 3);
        assert_eq!(geo.buttons[0].action, BannerAction::Reload);
        assert_eq!(geo.buttons[1].action, BannerAction::KeepMine);
        assert_eq!(geo.buttons[2].action, BannerAction::ShowDiff);
        // Left-to-right, non-overlapping.
        let (a, b, c) = (&geo.buttons[0], &geo.buttons[1], &geo.buttons[2]);
        assert!(a.rect.x + a.rect.w <= b.rect.x + 0.01);
        assert!(b.rect.x + b.rect.w <= c.rect.x + 0.01);
        // Buttons sit inside the panel and below the message field.
        for btn in &geo.buttons {
            assert!(btn.rect.x >= geo.panel_rect.x);
            assert!(btn.rect.x + btn.rect.w <= geo.panel_rect.x + geo.panel_rect.w + 0.01);
            assert!(btn.rect.y >= geo.field_rect.y + geo.field_rect.h);
        }
        // The conflict panel is taller than the plain info panel.
        let info = compute_banner_geometry(1200.0, BannerButtonsKind::None, 26.0);
        assert!(geo.panel_rect.h > info.panel_rect.h);
    }

    #[test]
    fn hit_test_matches_button_rects() {
        let geo = compute_banner_geometry(1200.0, BannerButtonsKind::Conflict, 26.0);
        let mid = &geo.buttons[1].rect;
        let (cx, cy) = (mid.x + mid.w / 2.0, mid.y + mid.h / 2.0);
        assert!(rect_contains(mid, cx, cy));
        // A point above the buttons (in the message field) misses them.
        assert!(geo
            .buttons
            .iter()
            .all(|b| !rect_contains(&b.rect, cx, geo.field_rect.y)));
    }

    #[test]
    fn long_message_grows_the_panel_and_pushes_buttons_below_it() {
        let kind = BannerButtonsKind::Message { is_copied: false };
        let short = compute_banner_geometry(700.0, kind, 26.0);
        let long = compute_banner_geometry(700.0, kind, 90.0);
        assert_eq!(long.buttons[0].action, BannerAction::CopyMessage);
        assert_eq!(long.buttons[1].action, BannerAction::Dismiss);
        assert!((long.panel_rect.h - short.panel_rect.h - 64.0).abs() < 0.01);
        for button in &long.buttons {
            assert!(button.rect.y >= long.field_rect.y + long.field_rect.h);
            assert!(button.rect.y + button.rect.h <= long.panel_rect.y + long.panel_rect.h);
        }
    }

    #[test]
    fn vault_offer_has_one_full_width_action() {
        let geo = compute_banner_geometry(900.0, BannerButtonsKind::InitializeVault, 26.0);
        assert_eq!(geo.buttons.len(), 1);
        assert_eq!(geo.buttons[0].action, BannerAction::InitializeVault);
        assert_eq!(geo.buttons[0].label, "Initialize vault");
    }
}
