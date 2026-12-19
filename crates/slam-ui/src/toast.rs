//! A notification over every screen (ADR-0154): the replay was saved; a click shows the file.
//!
//! The update side ([`Toast`]) keeps when it was shown and whether the pointer is over it, and
//! puts a [`ToastFrame`] into the snapshot; the draw side ([`ToastView`]) slides it in and out
//! by the frame's time. Neither allocates after it is made.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use crate::anim::{ease_out_cubic, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::notifications::{NotificationKind, push_card};
use crate::theme::{Animations, Theme, faded, typography};
use crate::widgets::{Look, push_left};

/// What the draw side needs; `Copy`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToastFrame {
    /// Shown or on its way out.
    pub visible: bool,
    /// When it last appeared or started to leave, by `visible`.
    pub since_ns: u64,
    /// The pointer is over it.
    pub hover: bool,
    /// Which entry of [`ToastLabels`] it shows: [`REPLAY_SAVED`] or an import notice.
    pub variant: u8,
    /// The hint line is the text given when the toast was shown ([`ToastText`]), not the
    /// entry's own.
    pub dynamic: bool,
    /// The toast carries an action button on its right ([`ToastLabels::action`]).
    pub action: bool,
    /// The pointer is over the action button.
    pub action_hover: bool,
    /// A success notice: a green strip and a check mark instead of the accent strip.
    pub success: bool,
    pub kind: NotificationKind,
    pub icon: Option<slam_text::Icon>,
    /// Wrapped card height in reference units (0 uses the minimum).
    pub content_height: u16,
    /// Horizontal displacement while dragged or returning to its place.
    pub drag_x: f32,
    /// Displacement at the start of a swipe dismissal.
    pub swipe_exit_x: f32,
    /// Whether a hidden toast is leaving after an explicit swipe.
    pub swipe_exit: bool,
    /// Horizontal offset and start time for the short snap-back animation.
    pub return_from_x: f32,
    pub return_since_ns: u64,
}

/// How a pointer gesture on the toast ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastRelease {
    #[default]
    None,
    /// A click completed on release without a drag.
    Click,
    /// A completed swipe; the notification history entry should be removed.
    Dismiss,
    /// The gesture belonged to the toast but did not complete as a click or dismissal.
    Consumed,
}

/// The text a toast shows in place of its entry's hint line; cloning it shares the string.
/// It rides next to the [`ToastFrame`], which stays `Copy`.
#[derive(Clone, Debug, Default)]
pub struct ToastText {
    /// Changes with each text: the draw side lays it out again when it does.
    pub key: u64,
    pub text: Arc<str>,
}

/// The variant of the replay toast; the others are notices of the app (ADR-0169).
pub const REPLAY_SAVED: u8 = 0;

/// Where the toast is: the window's upper right corner, below the toolbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToastLayout {
    pub rect: Rect,
    /// The action button's plate, inside `rect`; `None` for a toast without one.
    pub action: Option<Rect>,
    pub scale: f32,
    /// False while its entrance crosses the toolbar, so clicks still reach toolbar controls.
    pub pointer_enabled: bool,
}

impl ToastLayout {
    pub fn new(width: f32, height: f32, theme: &Theme) -> ToastLayout {
        ToastLayout::with_action(width, height, theme, false)
    }

    /// The layout of a toast that has an action button when `action`: it is wider by the
    /// button and its gap, so the text keeps its room.
    pub fn with_action(width: f32, height: f32, theme: &Theme, action: bool) -> ToastLayout {
        Self::with_height(width, height, theme, action, 0)
    }

    fn with_height(
        width: f32,
        height: f32,
        theme: &Theme,
        action: bool,
        content_height: u16,
    ) -> ToastLayout {
        let extra = if action {
            theme.toast_action_width + theme.toast_action_gap
        } else {
            0.0
        };
        let h = theme.toast_height.max(f32::from(content_height));
        // Keep the whole card below the toolbar on short windows too.
        let [toolbar_top, _, toolbar_bottom, _] = theme.toolbar_margins();
        let toolbar = toolbar_top + theme.toolbar_height + toolbar_bottom;
        let toolbar_px = toolbar * theme.scale(height);
        let scale = theme
            .scale(height)
            .min(width / (theme.toast_width + extra + 2.0 * theme.song_margin))
            .min((height - toolbar_px).max(0.0) / (h + 2.0 * theme.song_margin));
        let margin = theme.song_margin * scale;
        let gap = theme.toast_action_gap * scale;
        let button_w = theme.toast_action_width * scale;
        let extra = if action { button_w + gap } else { 0.0 };
        let (w, h) = (theme.toast_width * scale + extra, h * scale);
        let rect = Rect {
            x: width - margin - w,
            y: toolbar_px + margin,
            width: w,
            height: h,
        };
        let button_h = theme.toast_action_height * scale;
        let action = action.then_some(Rect {
            x: rect.x + rect.width - gap - button_w,
            y: rect.y + (h - button_h) / 2.0,
            width: button_w,
            height: button_h,
        });
        ToastLayout {
            rect,
            action,
            scale,
            pointer_enabled: true,
        }
    }
}

/// Shared animation pose for the input layout and draw path.
fn pose(
    frame: &ToastFrame,
    width: f32,
    layout: &ToastLayout,
    now_ns: u64,
    theme: &Theme,
) -> (f32, f32, f32) {
    if theme.animations == Animations::Off {
        return if frame.visible {
            (frame.drag_x, 0.0, 1.0)
        } else {
            (0.0, 0.0, 0.0)
        };
    }
    let transition = theme.toast_transition_distance.min(theme.song_margin) * layout.scale;
    if frame.visible {
        let t = progress(frame.since_ns, now_ns, Theme::ns(theme.toast_in_ms));
        let shown = ease_out_cubic(t);
        let (entry_y, alpha) = if theme.animations == Animations::Full {
            (-(1.0 - shown) * transition, shown)
        } else {
            (0.0, shown)
        };
        let return_x = if frame.return_since_ns == 0 || theme.animations != Animations::Full {
            0.0
        } else {
            frame.return_from_x
                * (1.0
                    - ease_out_cubic(progress(
                        frame.return_since_ns,
                        now_ns,
                        Theme::ns(theme.toast_return_ms),
                    )))
        };
        return (frame.drag_x + return_x, entry_y, alpha);
    }
    let t = progress(frame.since_ns, now_ns, Theme::ns(theme.toast_out_ms));
    if frame.since_ns == 0 || t >= 1.0 {
        return (0.0, 0.0, 0.0);
    }
    let eased = ease_out_cubic(t);
    if frame.swipe_exit {
        if theme.animations != Animations::Full {
            return (frame.swipe_exit_x, 0.0, 1.0 - eased);
        }
        let destination = (width - layout.rect.x + layout.rect.width).max(frame.swipe_exit_x);
        let extra = (destination - frame.swipe_exit_x).max(0.0);
        (frame.swipe_exit_x + extra * eased, 0.0, 1.0 - eased)
    } else if theme.animations == Animations::Full {
        (0.0, -transition * eased, 1.0 - eased)
    } else {
        (0.0, 0.0, 1.0 - eased)
    }
}

/// The toast on the update thread.
#[derive(Clone, Copy, Debug, Default)]
pub struct Toast {
    frame: ToastFrame,
    /// When it hides unless the pointer is over it.
    hide_at_ns: u64,
    show_ns: u64,
    gesture: Option<ToastGesture>,
    cancelled_gesture: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct ToastGesture {
    start_x: f32,
    start_y: f32,
    dragged: bool,
    rightward: bool,
    start_ns: u64,
}

impl Toast {
    /// A toast that stays `show_ms` once shown.
    pub fn new(theme: &Theme) -> Toast {
        Toast {
            show_ns: (theme.toast_show_ms.max(0.0) as f64 * 1e6) as u64,
            ..Toast::default()
        }
    }

    /// Shows it at `now_ns`, again if it is shown.
    pub fn show(&mut self, now_ns: u64) {
        self.show_variant(REPLAY_SAVED, now_ns);
    }

    /// Shows the entry `variant` of the labels at `now_ns`, again if it is shown.
    pub fn show_variant(&mut self, variant: u8, now_ns: u64) {
        self.frame.dynamic = false;
        self.frame.action = false;
        self.frame.success = false;
        self.frame.kind = NotificationKind::Info;
        self.frame.icon = None;
        self.frame.content_height = 0;
        self.show_entry(variant, now_ns);
    }

    /// Shows the entry `variant` with the hint line replaced by a [`ToastText`] the caller
    /// puts into the snapshot, at `now_ns`, again if it is shown.
    pub fn show_dynamic(&mut self, variant: u8, now_ns: u64) {
        self.frame.dynamic = true;
        self.frame.action = false;
        self.frame.success = false;
        self.frame.kind = NotificationKind::Info;
        self.frame.icon = None;
        self.frame.content_height = 0;
        self.show_entry(variant, now_ns);
    }

    /// [`Toast::show_dynamic`] with an action button on the toast's right.
    pub fn show_dynamic_action(&mut self, variant: u8, now_ns: u64) {
        self.show_dynamic(variant, now_ns);
        self.frame.action = true;
    }

    /// Marks the toast just shown as a success notice (green strip, check mark).
    pub fn mark_success(&mut self) {
        self.set_kind(NotificationKind::Success);
    }

    pub fn set_kind(&mut self, kind: NotificationKind) {
        self.frame.kind = kind;
        self.frame.success = kind == NotificationKind::Success;
    }

    pub fn set_icon(&mut self, icon: slam_text::Icon) {
        self.frame.icon = Some(icon);
    }

    pub fn set_content_height(&mut self, height: u16) {
        self.frame.content_height = height;
    }

    /// Suppresses the toast when the notification centre takes over its presentation.
    pub fn dismiss(&mut self, now_ns: u64) {
        if self.frame.visible {
            self.hide(now_ns);
        }
        // An already leaving card must not cover the centre, either.
        self.frame.since_ns = 0;
        self.frame.swipe_exit = false;
    }

    /// The layout of the toast as it is shown now, with its button when it has one.
    pub fn layout(&self, width: f32, height: f32, theme: &Theme) -> ToastLayout {
        ToastLayout::with_height(
            width,
            height,
            theme,
            self.frame.action,
            self.frame.content_height,
        )
    }

    /// The animated rectangle used for pointer input, identical to the view's placement.
    pub fn layout_at(&self, width: f32, height: f32, theme: &Theme, now_ns: u64) -> ToastLayout {
        let mut layout = self.layout(width, height, theme);
        let (dx, dy, _) = pose(&self.frame, width, &layout, now_ns, theme);
        layout.rect.x += dx;
        layout.rect.y += dy;
        layout.pointer_enabled = !self.frame.visible
            || theme.animations == Animations::Off
            || progress(self.frame.since_ns, now_ns, Theme::ns(theme.toast_in_ms)) > 0.0;
        if let Some(action) = &mut layout.action {
            action.x += dx;
            action.y += dy;
        }
        layout
    }

    fn show_entry(&mut self, variant: u8, now_ns: u64) {
        self.cancelled_gesture |= self.gesture.is_some();
        self.gesture = None;
        self.frame.drag_x = 0.0;
        self.frame.swipe_exit_x = 0.0;
        self.frame.swipe_exit = false;
        self.frame.return_from_x = 0.0;
        self.frame.return_since_ns = 0;
        self.frame.variant = variant;
        self.frame.hover = false;
        self.frame.action_hover = false;
        self.frame.visible = true;
        self.frame.since_ns = now_ns;
        self.hide_at_ns = now_ns.saturating_add(self.show_ns);
    }

    pub fn is_shown(&self) -> bool {
        self.frame.visible
    }

    /// Hides it once its time is up and the pointer is not over it.
    pub fn tick(&mut self, now_ns: u64) {
        if self.frame.visible
            && self.gesture.is_none()
            && !self.frame.hover
            && now_ns >= self.hide_at_ns
        {
            self.hide(now_ns);
        }
    }

    /// Follows the pointer at `x`, `y`.
    pub fn pointer(&mut self, x: f32, y: f32, layout: &ToastLayout, now_ns: u64) {
        let over = self.frame.visible && layout.pointer_enabled && layout.rect.contains(x, y);
        if self.frame.hover && !over {
            // Out again: a little more time to read it.
            self.hide_at_ns = self.hide_at_ns.max(now_ns.saturating_add(self.show_ns / 2));
        }
        self.frame.hover = over;
        self.frame.action_hover = over && layout.action.is_some_and(|a| a.contains(x, y));
    }

    /// Captures a press inside the toast. The click is deferred until release so a drag can
    /// dismiss the notification without also triggering its action.
    pub fn begin_gesture(&mut self, x: f32, y: f32, layout: &ToastLayout, now_ns: u64) -> bool {
        self.cancelled_gesture = false;
        if !self.frame.visible || !layout.pointer_enabled || !layout.rect.contains(x, y) {
            return false;
        }
        self.gesture = Some(ToastGesture {
            start_x: x,
            start_y: y,
            dragged: false,
            rightward: false,
            start_ns: now_ns,
        });
        self.frame.drag_x = 0.0;
        self.frame.return_from_x = 0.0;
        self.frame.return_since_ns = 0;
        self.frame.hover = true;
        self.frame.action_hover = layout.action.is_some_and(|a| a.contains(x, y));
        self.hide_at_ns = self.hide_at_ns.max(now_ns.saturating_add(self.show_ns));
        true
    }

    /// Moves an active pointer gesture and returns true while the toast owns the pointer.
    pub fn move_gesture(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToastLayout,
        now_ns: u64,
        _theme: &Theme,
    ) -> bool {
        let Some(mut gesture) = self.gesture else {
            return false;
        };
        let dx = x - gesture.start_x;
        let dy = y - gesture.start_y;
        let slop = (8.0 * 768.0 / 1080.0) * layout.scale;
        if !gesture.dragged && dx.abs().max(dy.abs()) > slop {
            gesture.dragged = true;
            gesture.rightward = dx > dy.abs();
        }
        self.gesture = Some(gesture);
        if gesture.dragged && gesture.rightward {
            let dx = dx.max(0.0);
            self.frame.drag_x = dx;
            self.frame.hover = false;
            self.frame.action_hover = false;
            self.hide_at_ns = self.hide_at_ns.max(now_ns.saturating_add(self.show_ns));
        } else if gesture.dragged {
            self.frame.drag_x = 0.0;
            self.frame.hover = false;
            self.frame.action_hover = false;
        }
        true
    }

    /// Ends a captured gesture. A short right swipe snaps back; a longer one dismisses.
    pub fn release_gesture(
        &mut self,
        x: f32,
        y: f32,
        layout: &ToastLayout,
        now_ns: u64,
        _theme: &Theme,
    ) -> ToastRelease {
        let Some(mut gesture) = self.gesture.take() else {
            return if std::mem::take(&mut self.cancelled_gesture) {
                ToastRelease::Consumed
            } else {
                ToastRelease::None
            };
        };
        let dx_signed = x - gesture.start_x;
        let dx = dx_signed.max(0.0);
        let dy = y - gesture.start_y;
        let slop = (8.0 * 768.0 / 1080.0) * layout.scale;
        if !gesture.dragged && dx_signed.abs().max(dy.abs()) > slop {
            gesture.dragged = true;
            gesture.rightward = dx_signed > dy.abs();
        }
        if !gesture.dragged && layout.rect.contains(x, y) {
            self.hide(now_ns);
            return ToastRelease::Click;
        }
        if gesture.dragged && gesture.rightward {
            let visual_dx = dx;
            self.frame.drag_x = visual_dx;
            let elapsed = now_ns.saturating_sub(gesture.start_ns);
            let flick_threshold = 48.0 * 768.0 / 1080.0 * layout.scale;
            let dismiss_threshold = (layout.rect.width * 0.30).max(0.0);
            if dx >= dismiss_threshold || (dx >= flick_threshold && elapsed <= 200_000_000) {
                self.frame.swipe_exit = true;
                self.frame.swipe_exit_x = visual_dx;
                self.hide(now_ns);
                self.frame.swipe_exit = true;
                self.frame.swipe_exit_x = visual_dx;
                return ToastRelease::Dismiss;
            }
            self.frame.return_from_x = self.frame.drag_x;
            self.frame.return_since_ns = now_ns;
            self.frame.drag_x = 0.0;
            self.frame.hover = false;
            self.frame.action_hover = false;
            self.hide_at_ns = now_ns.saturating_add(self.show_ns);
            return ToastRelease::Consumed;
        }
        self.frame.hover = layout.rect.contains(x, y);
        self.frame.action_hover =
            self.frame.hover && layout.action.is_some_and(|a| a.contains(x, y));
        ToastRelease::Consumed
    }

    /// A press at `x`, `y` on the action button of the shown toast: true when it lands
    /// there, and the toast hides. The caller runs the action.
    pub fn press_action(&mut self, x: f32, y: f32, layout: &ToastLayout, now_ns: u64) -> bool {
        let on_button = self.frame.visible
            && self.frame.action
            && layout.action.is_some_and(|a| a.contains(x, y));
        if on_button {
            self.hide(now_ns);
        }
        on_button
    }

    /// A press at `x`, `y`: true when it lands on the shown toast, which then hides. The
    /// press is the toast's.
    pub fn press(&mut self, x: f32, y: f32, layout: &ToastLayout, now_ns: u64) -> bool {
        if !self.frame.visible || !layout.rect.contains(x, y) {
            return false;
        }
        self.hide(now_ns);
        true
    }

    fn hide(&mut self, now_ns: u64) {
        self.cancelled_gesture |= self.gesture.is_some();
        self.gesture = None;
        self.frame.visible = false;
        self.frame.hover = false;
        self.frame.action_hover = false;
        if !self.frame.swipe_exit {
            self.frame.drag_x = 0.0;
        }
        self.frame.since_ns = now_ns;
    }

    pub fn frame(&self) -> ToastFrame {
        self.frame
    }
}

/// One text pair of the toast, already localised.
#[derive(Clone, Debug)]
pub struct ToastEntry {
    pub title: String,
    pub hint: String,
}

/// The toast's texts, already localised: entry `i` is shown for the frame's variant `i`.
#[derive(Clone, Debug)]
pub struct ToastLabels {
    pub entries: Vec<ToastEntry>,
    /// The text of the action button ("Show in folder").
    pub action: String,
}

/// Measures wrapped toast text in reference units, once on publication or relocalization.
pub fn content_height(registry: Arc<FontRegistry>, theme: &Theme, title: &str, body: &str) -> u16 {
    let mut typesetter = Typesetter::new(registry, theme.font_weight);
    let mut title = Line::new(title);
    let mut body = Line::new(body);
    let width = text_width(theme);
    typesetter.lay_out_wrapped(
        &mut title,
        theme.semibold_face(typography::settings::TILE_TITLE),
        width,
    );
    typesetter.lay_out_wrapped(
        &mut body,
        theme.regular_face(typography::settings::SMALL),
        width,
    );
    (title.layout.height()
        + body.layout.height()
        + theme.toast_pad * 2.0
        + theme.toast_action_gap * 0.3)
        .ceil()
        .clamp(0.0, f32::from(u16::MAX)) as u16
}

fn text_width(theme: &Theme) -> f32 {
    (theme.toast_width
        - theme.toast_pad * 3.0
        - theme.toast_strip
        - theme.toast_icon
        - theme.toast_action_gap)
        .max(0.0)
}

/// The toast on the draw thread.
pub struct ToastView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    title: Vec<Line>,
    hint: Vec<Line>,
    /// The hint line of a dynamic toast and the text it was laid out from.
    body: Line,
    body_seen: Option<(u64, Arc<str>)>,
    /// The action button's label.
    action: Line,
}

impl std::fmt::Debug for ToastView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastView").finish_non_exhaustive()
    }
}

impl ToastView {
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, labels: &ToastLabels) -> ToastView {
        let mut view = ToastView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 0.0,
            title: labels.entries.iter().map(|e| Line::new(&e.title)).collect(),
            hint: labels.entries.iter().map(|e| Line::new(&e.hint)).collect(),
            body: Line::new(""),
            body_seen: None,
            action: Line::new(&labels.action),
            theme,
        };
        view.lay_out(1.0);
        view
    }

    /// Takes another interface scale (ADR-0230); the texts are laid out again at the next
    /// `push`, which sees the scale changed. Nothing when it is the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        self.theme.set_ui_scale(ui_scale);
    }

    /// Lays the texts out for a `width` × `height` window ahead of the first showing there.
    /// Allocates: call it off the hot paths.
    pub fn lay_out_for(&mut self, width: f32, height: f32) {
        let scale = ToastLayout::new(width, height, &self.theme).scale;
        if scale != self.scale {
            self.lay_out(scale);
        }
    }

    /// How many glyphs of its texts are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.title
            .iter()
            .chain(&self.hint)
            .chain([&self.body, &self.action])
            .flat_map(|l| l.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    fn lay_out(&mut self, scale: f32) {
        self.scale = scale;
        for title in &mut self.title {
            self.type_setter.lay_out_wrapped(
                title,
                self.theme
                    .semibold_face(typography::settings::TILE_TITLE * scale),
                text_width(&self.theme) * scale,
            );
        }
        for hint in &mut self.hint {
            self.type_setter.lay_out_wrapped(
                hint,
                self.theme.regular_face(typography::settings::SMALL * scale),
                text_width(&self.theme) * scale,
            );
        }
        self.lay_out_body();
        self.type_setter.lay_out_wrapped(
            &mut self.action,
            self.theme.semibold_face(typography::settings::BODY * scale),
            (self.theme.toast_action_width - self.theme.toast_pad) * scale,
        );
    }

    fn lay_out_body(&mut self) {
        self.type_setter.lay_out_wrapped(
            &mut self.body,
            self.theme
                .regular_face(typography::settings::SMALL * self.scale),
            text_width(&self.theme) * self.scale,
        );
    }

    /// Lays the dynamic text out again when it is not the one laid out. Allocates once per
    /// new text, as the toolbar's clock.
    fn follow(&mut self, words: &ToastText) {
        let same = self
            .body_seen
            .as_ref()
            .is_some_and(|(key, text)| *key == words.key && Arc::ptr_eq(text, &words.text));
        if same {
            return;
        }
        self.body_seen = Some((words.key, Arc::clone(&words.text)));
        self.body.text.clear();
        self.body.text.push_str(&words.text);
        self.lay_out_body();
    }

    /// Draws the toast of `frame` at `now_ns` on a `width` x `height` window. Does not
    /// allocate once laid out at the window's scale.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        frame: &ToastFrame,
        words: &ToastText,
        width: f32,
        height: f32,
        now_ns: u64,
        white: AtlasRegion,
    ) {
        let layout = ToastLayout::with_height(
            width,
            height,
            &self.theme,
            frame.action,
            frame.content_height,
        );
        if layout.scale != self.scale {
            self.lay_out(layout.scale);
        }
        let (dx, dy, shown) = pose(frame, width, &layout, now_ns, &self.theme);
        if shown <= 0.0 {
            return;
        }
        if frame.dynamic {
            self.follow(words);
        }
        let variant = usize::from(frame.variant);
        let hint_of = if frame.dynamic {
            Some(&self.body)
        } else {
            self.hint.get(variant)
        };
        let (Some(title), Some(hint_line)) = (self.title.get(variant), hint_of) else {
            return;
        };
        let theme = &self.theme;
        let scale = layout.scale;
        let rect = Rect {
            x: layout.rect.x + dx,
            y: layout.rect.y + dy,
            ..layout.rect
        };
        let fill = if theme.toolbar_style == crate::toolbar::ToolbarStyle::Fade {
            // The Fade popups' fill; the hover only lifts it a little.
            if frame.hover {
                crate::notifications::blend(theme.widget_popup_fill, theme.bg[3], 0.5)
            } else {
                theme.widget_popup_fill
            }
        } else if frame.hover {
            theme.bg[3]
        } else {
            theme.bg[2]
        };
        let tint = if frame.success {
            theme.success
        } else {
            frame.kind.colour(theme)
        };
        push_card(
            shapes,
            white,
            rect,
            faded(fill, shown),
            Some((theme.toast_strip * scale, faded(tint, shown))),
            theme,
            scale,
            true,
        );
        let side = (theme.toast_icon + theme.toast_pad * 0.5) * scale;
        let mark = Rect {
            x: rect.x + (theme.toast_strip + theme.toast_pad) * scale,
            y: rect.y + (rect.height - side) / 2.0,
            width: side,
            height: side,
        };
        crate::widgets::draw(
            shapes,
            white,
            &mark,
            faded(tint, shown * 0.18),
            Look::Round,
            theme,
            scale,
        );
        let glyph_side = side * 0.65;
        if frame.kind == NotificationKind::Error {
            crate::widgets::push_cross(
                shapes,
                white,
                mark.centre(),
                glyph_side,
                faded(tint, shown),
            );
        } else {
            crate::text::push_icon(
                text,
                glyphs,
                frame.icon.unwrap_or_else(|| {
                    if frame.success {
                        slam_text::Icon::Check
                    } else {
                        frame.kind.icon()
                    }
                }),
                [
                    mark.x + (side - glyph_side) / 2.0,
                    mark.y + (side - glyph_side) / 2.0,
                ],
                glyph_side,
                faded(tint, shown),
                theme,
            );
        }
        let pad = mark.x + mark.width + theme.toast_action_gap * scale - rect.x;
        let gap = theme.toast_action_gap * 0.3 * scale;
        let text_height = title.layout.height() + hint_line.layout.height() + gap;
        let title_rect = Rect {
            x: rect.x,
            y: rect.y + (rect.height - text_height) / 2.0,
            width: rect.width,
            height: title.layout.height(),
        };
        push_left(
            text,
            title,
            &title_rect,
            pad,
            faded(theme.text, shown),
            glyphs,
            theme,
        );
        let lower = Rect {
            y: title_rect.y + title_rect.height + gap,
            height: hint_line.layout.height(),
            ..title_rect
        };
        if let Some(button) = layout.action {
            let plate = Rect {
                x: button.x + dx,
                y: button.y + dy,
                ..button
            };
            let fading = theme.toolbar_style == crate::toolbar::ToolbarStyle::Fade;
            let fill = if frame.hover || frame.action_hover {
                theme.toast_action_hover_fill
            } else {
                theme.toast_action_fill
            };
            // The Fade style's controls have a plate under the pointer only.
            if !fading || frame.action_hover {
                crate::widgets::draw(
                    shapes,
                    white,
                    &plate,
                    faded(fill, shown),
                    Look::Round,
                    theme,
                    scale,
                );
            }
            let label_pad = (plate.width - self.action.layout.width()) / 2.0;
            push_left(
                text,
                &self.action,
                &plate,
                label_pad,
                faded(theme.primary_light, shown),
                glyphs,
                theme,
            );
        }
        let hint: Color = faded(theme.text, 0.70);
        push_left(
            text,
            hint_line,
            &lower,
            pad,
            faded(hint, shown),
            glyphs,
            theme,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn it_shows_hides_after_its_time_and_waits_while_hovered() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        assert!(!toast.is_shown());
        toast.show(100 * MS);
        assert!(toast.is_shown());
        let show = theme.toast_show_ms as u64;
        toast.tick((100 + show - 1) * MS);
        assert!(toast.is_shown());
        // Hovered, it stays past its time.
        let [x, y] = layout.rect.centre();
        toast.pointer(x, y, &layout, 200 * MS);
        assert!(toast.frame().hover);
        toast.tick((100 + show + 1000) * MS);
        assert!(toast.is_shown());
        // Left, it waits a little more, then goes.
        toast.pointer(0.0, 0.0, &layout, (100 + show + 1000) * MS);
        toast.tick((100 + show + 1001) * MS);
        assert!(toast.is_shown());
        toast.tick((100 + 3 * show) * MS);
        assert!(!toast.is_shown());
    }

    #[test]
    fn a_press_on_it_is_taken_and_hides_it_elsewhere_not() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        let [x, y] = layout.rect.centre();
        // Hidden, it takes nothing.
        assert!(!toast.press(x, y, &layout, 0));
        toast.show(MS);
        assert!(!toast.press(10.0, 10.0, &layout, 2 * MS));
        assert!(toast.is_shown());
        assert!(toast.press(x, y, &layout, 3 * MS));
        assert!(!toast.is_shown());
        assert_eq!(toast.frame().since_ns, 3 * MS);
    }

    #[test]
    fn a_dynamic_toast_is_marked_and_a_plain_one_clears_the_mark() {
        let mut toast = Toast::new(&Theme::default());
        toast.show_dynamic(14, MS);
        assert!(toast.is_shown());
        assert!(toast.frame().dynamic);
        assert_eq!(toast.frame().variant, 14);
        toast.show_variant(1, 2 * MS);
        assert!(!toast.frame().dynamic);
        toast.show(3 * MS);
        assert_eq!(toast.frame().variant, REPLAY_SAVED);
        assert!(!toast.frame().dynamic);
    }

    #[test]
    fn it_sits_below_the_toolbar_in_the_upper_right_corner() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        assert!(layout.rect.x + layout.rect.width < 1280.0);
        assert!(layout.rect.y >= theme.toolbar_height * layout.scale);
        assert!(layout.rect.y + layout.rect.height < 720.0);
        assert!(layout.rect.x > 640.0 && layout.rect.y < 240.0);
    }

    #[test]
    fn the_action_button_is_inside_a_wider_toast_and_takes_its_own_press() {
        let theme = Theme::default();
        let plain = ToastLayout::new(1280.0, 720.0, &theme);
        assert!(plain.action.is_none());
        let mut toast = Toast::new(&theme);
        toast.show_dynamic_action(14, MS);
        assert!(toast.frame().action);
        let layout = toast.layout(1280.0, 720.0, &theme);
        let button = layout.action.unwrap();
        // Wider by the button, still in the same corner, the button inside on the right.
        assert!(layout.rect.width > plain.rect.width);
        assert_eq!(
            layout.rect.x + layout.rect.width,
            plain.rect.x + plain.rect.width
        );
        assert!(
            button.x >= layout.rect.x
                && button.x + button.width <= layout.rect.x + layout.rect.width
        );
        assert!(
            button.y >= layout.rect.y
                && button.y + button.height <= layout.rect.y + layout.rect.height
        );
        // Hover follows the button, not the toast.
        let [bx, by] = button.centre();
        toast.pointer(layout.rect.x + 4.0, by, &layout, 2 * MS);
        assert!(toast.frame().hover && !toast.frame().action_hover);
        toast.pointer(bx, by, &layout, 3 * MS);
        assert!(toast.frame().action_hover);
        // A press beside the button is not the button's; on it, it hides the toast.
        assert!(!toast.press_action(layout.rect.x + 4.0, by, &layout, 4 * MS));
        assert!(toast.is_shown());
        assert!(toast.press_action(bx, by, &layout, 5 * MS));
        assert!(!toast.is_shown() && !toast.frame().action_hover);
        // Hidden, it takes nothing.
        assert!(!toast.press_action(bx, by, &layout, 6 * MS));
    }

    #[test]
    fn a_success_mark_lasts_until_the_next_toast() {
        let mut toast = Toast::new(&Theme::default());
        toast.show_dynamic_action(14, MS);
        assert!(!toast.frame().success);
        toast.mark_success();
        assert!(toast.frame().success);
        toast.show_variant(1, 2 * MS);
        assert!(!toast.frame().success);
    }

    #[test]
    fn a_toast_shown_without_the_button_has_none() {
        let theme = Theme::default();
        let mut toast = Toast::new(&theme);
        toast.show_dynamic_action(14, MS);
        toast.show_dynamic(14, 2 * MS);
        assert!(!toast.frame().action);
        let layout = toast.layout(1280.0, 720.0, &theme);
        assert!(layout.action.is_none());
        let [x, y] = layout.rect.centre();
        assert!(!toast.press_action(x, y, &layout, 3 * MS));
    }

    #[test]
    fn a_gesture_click_is_delivered_only_on_release() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let [x, y] = layout.rect.centre();
        assert!(toast.begin_gesture(x, y, &layout, 2 * MS));
        assert!(toast.is_shown());
        assert_eq!(
            toast.release_gesture(x, y, &layout, 3 * MS, &theme),
            ToastRelease::Click
        );
        assert!(!toast.is_shown());
    }

    #[test]
    fn a_short_swipe_is_consumed_and_animated_back_to_its_place() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let [x, y] = layout.rect.centre();
        assert!(toast.begin_gesture(x, y, &layout, 2 * MS));
        assert!(toast.move_gesture(x + 24.0, y, &layout, 3 * MS, &theme));
        assert_eq!(
            toast.release_gesture(x + 24.0, y, &layout, 4 * MS, &theme),
            ToastRelease::Consumed
        );
        assert!(toast.is_shown());
        let moved = toast.layout_at(1280.0, 720.0, &theme, 4 * MS);
        assert!(moved.rect.x > layout.rect.x);
        let returned = toast.layout_at(1280.0, 720.0, &theme, 300 * MS);
        assert!((returned.rect.x - layout.rect.x).abs() < 0.1);
    }

    #[test]
    fn a_complete_swipe_dismisses_without_delivering_a_click() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let [x, y] = layout.rect.centre();
        assert!(toast.begin_gesture(x, y, &layout, 2 * MS));
        let swipe = layout.rect.width * 0.4;
        assert_eq!(
            toast.release_gesture(x + swipe, y, &layout, 4 * MS, &theme),
            ToastRelease::Dismiss
        );
        assert!(!toast.is_shown());
        assert!(toast.frame().swipe_exit);
        let leaving = pose(&toast.frame(), 1280.0, &layout, 4 * MS, &theme);
        assert!(leaving.0 >= swipe && leaving.2 > 0.0);
    }

    #[test]
    fn timeout_waits_until_a_captured_gesture_is_released() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let [x, y] = layout.rect.centre();
        assert!(toast.begin_gesture(x, y, &layout, 2 * MS));
        toast.tick(10_000 * MS);
        assert!(toast.is_shown());
        assert_eq!(
            toast.release_gesture(x, y, &layout, 10_001 * MS, &theme),
            ToastRelease::Click
        );
    }

    #[test]
    fn replacing_a_toast_invalidates_its_captured_gesture() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let [x, y] = layout.rect.centre();
        assert!(toast.begin_gesture(x, y, &layout, 2 * MS));
        toast.show_variant(1, 3 * MS);
        assert_eq!(
            toast.release_gesture(x, y, &layout, 4 * MS, &theme),
            ToastRelease::Consumed
        );
        assert!(toast.is_shown());
        assert!(toast.begin_gesture(x, y, &layout, 5 * MS));
        assert_eq!(
            toast.release_gesture(x, y, &layout, 6 * MS, &theme),
            ToastRelease::Click
        );
    }

    #[test]
    fn a_quick_flick_dismisses_at_the_scaled_distance() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let [x, y] = layout.rect.centre();
        assert!(toast.begin_gesture(x, y, &layout, 2 * MS));
        assert_eq!(
            toast.release_gesture(x + 40.0, y, &layout, 3 * MS, &theme),
            ToastRelease::Dismiss
        );
        assert!(!toast.is_shown());
    }

    #[test]
    fn reduced_motion_fades_without_moving_the_toast() {
        let theme = Theme::default().with_animations(Animations::Reduced, 1.0);
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let frame = toast.frame();
        let pose = pose(&frame, 1280.0, &layout, frame.since_ns + 100 * MS, &theme);
        assert_eq!(pose.1, 0.0);
        assert!(pose.2 > 0.0 && pose.2 < 1.0);
        assert!(
            !toast
                .layout_at(1280.0, 720.0, &theme, frame.since_ns)
                .pointer_enabled
        );
        assert!(
            toast
                .layout_at(1280.0, 720.0, &theme, frame.since_ns + 1)
                .pointer_enabled
        );
    }

    #[test]
    fn full_entrance_starts_at_the_toolbar_edge_and_does_not_capture_there() {
        let theme = Theme::default();
        let mut toast = Toast::new(&theme);
        toast.show(MS);
        let layout = toast.layout_at(1280.0, 720.0, &theme, MS);
        let toolbar_bottom = theme.toolbar_extent() * theme.scale(720.0);
        assert!((layout.rect.y - toolbar_bottom).abs() < 0.1);
        assert!(!layout.pointer_enabled);
        assert!(
            toast
                .layout_at(1280.0, 720.0, &theme, MS + Theme::ns(theme.toast_in_ms))
                .pointer_enabled
        );
    }
}
