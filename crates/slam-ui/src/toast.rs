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

use crate::anim::{ease_out_cubic, ease_out_quint, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::notifications::NotificationKind;
use crate::theme::{Animations, Theme, faded, typography};
use crate::widgets::{Look, push_left};

/// What the draw side needs; `Copy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

/// Where the toast is: the window's lower right corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToastLayout {
    pub rect: Rect,
    /// The action button's plate, inside `rect`; `None` for a toast without one.
    pub action: Option<Rect>,
    pub scale: f32,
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
        let scale = theme
            .scale(height)
            .min(width / (theme.toast_width + extra + 2.0 * theme.song_margin))
            .min(height / (h + 3.0 * theme.song_margin + theme.song_detail_size * 1.5));
        let margin = theme.song_margin * scale;
        let gap = theme.toast_action_gap * scale;
        let button_w = theme.toast_action_width * scale;
        let extra = if action { button_w + gap } else { 0.0 };
        let (w, h) = (theme.toast_width * scale + extra, h * scale);
        // Above the screens' hint line at the bottom.
        let hint_line = theme.song_detail_size * scale * 1.5;
        let rect = Rect {
            x: width - margin - w,
            y: height - 2.0 * margin - hint_line - h,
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
        }
    }
}

/// The toast on the update thread.
#[derive(Clone, Copy, Debug, Default)]
pub struct Toast {
    frame: ToastFrame,
    /// When it hides unless the pointer is over it.
    hide_at_ns: u64,
    show_ns: u64,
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

    pub fn dismiss(&mut self, now_ns: u64) {
        if self.frame.visible {
            self.hide(now_ns);
        }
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
        if self.frame.visible && theme.animations == Animations::Full {
            let shown = ease_out_quint(progress(
                self.frame.since_ns,
                now_ns,
                Theme::ns(theme.toast_in_ms),
            ));
            let dx = (1.0 - shown) * (width - layout.rect.x);
            layout.rect.x += dx;
            if let Some(action) = &mut layout.action {
                action.x += dx;
            }
        }
        layout
    }

    fn show_entry(&mut self, variant: u8, now_ns: u64) {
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
        if self.frame.visible && !self.frame.hover && now_ns >= self.hide_at_ns {
            self.hide(now_ns);
        }
    }

    /// Follows the pointer at `x`, `y`.
    pub fn pointer(&mut self, x: f32, y: f32, layout: &ToastLayout, now_ns: u64) {
        let over = self.frame.visible && layout.rect.contains(x, y);
        if self.frame.hover && !over {
            // Out again: a little more time to read it.
            self.hide_at_ns = self.hide_at_ns.max(now_ns.saturating_add(self.show_ns / 2));
        }
        self.frame.hover = over;
        self.frame.action_hover = over && layout.action.is_some_and(|a| a.contains(x, y));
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
        self.frame.visible = false;
        self.frame.hover = false;
        self.frame.action_hover = false;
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
    typesetter.lay_out_wrapped(&mut title, theme.heading_face(typography::LG), width);
    typesetter.lay_out_wrapped(&mut body, theme.note_face(1.0), width);
    (title.layout.height()
        + body.layout.height()
        + theme.widget_pad * 2.0
        + theme.toast_action_gap * 0.3)
        .ceil()
        .clamp(0.0, f32::from(u16::MAX)) as u16
}

fn text_width(theme: &Theme) -> f32 {
    (theme.toast_width
        - theme.widget_pad * 3.0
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
                self.theme.heading_face(typography::LG * scale),
                text_width(&self.theme) * scale,
            );
        }
        for hint in &mut self.hint {
            self.type_setter.lay_out_wrapped(
                hint,
                self.theme.note_face(scale),
                text_width(&self.theme) * scale,
            );
        }
        self.lay_out_body();
        self.type_setter.lay_out_wrapped(
            &mut self.action,
            self.theme.semibold_face(typography::MD * scale),
            (self.theme.toast_action_width - self.theme.widget_pad) * scale,
        );
    }

    fn lay_out_body(&mut self) {
        self.type_setter.lay_out_wrapped(
            &mut self.body,
            self.theme.note_face(self.scale),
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
        let ms = |ms: f32| (ms.max(0.0) as f64 * 1e6) as u64;
        // In it decelerates onto its place; out it eases away.
        let shown = if self.theme.animations == Animations::Off {
            if frame.visible {
                1.0
            } else {
                return;
            }
        } else if frame.visible {
            ease_out_quint(progress(frame.since_ns, now_ns, ms(self.theme.toast_in_ms)))
        } else {
            let t = progress(frame.since_ns, now_ns, ms(self.theme.toast_out_ms));
            if frame.since_ns == 0 || t >= 1.0 {
                return;
            }
            1.0 - ease_out_cubic(t)
        };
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
        // From the right edge onto its place.
        let slide = if self.theme.animations == Animations::Full {
            (1.0 - shown) * (width - layout.rect.x)
        } else {
            0.0
        };
        let rect = Rect {
            x: layout.rect.x + slide,
            ..layout.rect
        };
        let fill = if frame.hover {
            theme.bg[3]
        } else {
            theme.bg[2]
        };
        let tint = if frame.success {
            theme.success
        } else {
            frame.kind.colour(theme)
        };
        crate::widgets::draw(
            shapes,
            white,
            &rect,
            faded(fill, shown),
            Look::Panel,
            theme,
            scale,
        );
        let strip = Rect {
            width: theme.toast_strip * scale,
            y: rect.y + 2.0 * scale,
            height: (rect.height - 4.0 * scale).max(0.0),
            ..rect
        };
        crate::widgets::draw(
            shapes,
            white,
            &strip,
            faded(tint, shown),
            Look::Strip,
            theme,
            scale,
        );
        let side = (theme.toast_icon + theme.widget_pad * 0.5) * scale;
        let mark = Rect {
            x: rect.x + strip.width + theme.widget_pad * scale,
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
                x: button.x + slide,
                ..button
            };
            let fill = if frame.action_hover {
                theme.toast_action_hover_fill
            } else {
                theme.toast_action_fill
            };
            crate::widgets::draw(
                shapes,
                white,
                &plate,
                faded(fill, shown),
                Look::Round,
                theme,
                scale,
            );
            let label_pad = (plate.width - self.action.layout.width()) / 2.0;
            push_left(
                text,
                &self.action,
                &plate,
                label_pad,
                faded(theme.text, shown),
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
    fn it_sits_in_the_lower_right_corner() {
        let theme = Theme::default();
        let layout = ToastLayout::new(1280.0, 720.0, &theme);
        assert!(layout.rect.x + layout.rect.width < 1280.0);
        assert!(layout.rect.y + layout.rect.height < 720.0);
        assert!(layout.rect.x > 640.0 && layout.rect.y > 360.0);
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
}
