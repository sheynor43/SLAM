//! Where the player's parts are (ADR-0232): the chip or the pill in the bar, and the popup
//! under it. Pure functions of the window, the theme and the measured texts, shared by hit
//! testing (update) and drawing.

use std::sync::Arc;

use slam_text::FontRegistry;

use super::{PlayerRects, ToolbarLayout};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::Theme;
use crate::toolbar::{Slot, Target, ToolbarPlayer, pin_plate};

/// The chip's and the pill's sizes in design pixels (the pins' unit), times the bar's scale.
pub(super) mod design {
    /// The title's and the artist's size in the chip and the pill.
    pub const TITLE: f32 = 14.0;
    pub const ARTIST: f32 = 12.0;
    pub const CHIP_PAD: f32 = 5.0;
    pub const THUMB: f32 = 26.0;
    pub const GAP: f32 = 7.0;
    pub const BARS: f32 = 14.0;
    pub const CHIP_MAX: f32 = 270.0;
    pub const PILL_PAD: f32 = 4.0;
    pub const DISC: f32 = 28.0;
    pub const BUTTON: f32 = 26.0;
    pub const DOT: f32 = 6.0;
    pub const PILL_MAX: f32 = 430.0;
    /// The queue button stands a little apart from the transport buttons.
    pub const QUEUE_GAP: f32 = 6.0;
}

/// The widths of the title and the artist at the design size, for the layout: measured by
/// the update side when the track changes, so that the layout needs no shaping.
pub fn player_text_widths(
    registry: Arc<FontRegistry>,
    theme: &Theme,
    title: &str,
    artist: &str,
) -> [f32; 2] {
    let mut typesetter = Typesetter::new(registry, theme.font_weight);
    let mut line = Line::new(title);
    typesetter.lay_out_face(&mut line, theme.semibold_face(design::TITLE));
    let title = line.layout.width();
    line.text.clear();
    line.text.push_str(artist);
    typesetter.lay_out_face(&mut line, theme.regular_face(design::ARTIST));
    [title, line.layout.width()]
}

/// The one-line widths of a queue row's title and artist, or a playlist row's name and
/// detail, at the design size (scale 1): measured by the update side when the model is
/// built, so that the rows' heights need no shaping (ADR-0233).
pub fn row_text_widths(
    registry: Arc<FontRegistry>,
    theme: &Theme,
    title: &str,
    artist: &str,
) -> [f32; 2] {
    use crate::theme::typography;
    let mut typesetter = Typesetter::new(registry, theme.font_weight);
    let mut line = Line::new(title);
    typesetter.lay_out_face(&mut line, theme.semibold_face(typography::LG));
    let title = line.layout.width();
    line.text.clear();
    line.text.push_str(artist);
    typesetter.lay_out_face(&mut line, theme.regular_face(typography::MD));
    [title, line.layout.width()]
}

/// The parts of the chip (the button view).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChipParts {
    pub plate: Rect,
    pub thumb: Rect,
    /// The beat bars; no width when the chip is too narrow for them.
    pub bars: Rect,
    /// Where the title and the artist go, one after the other.
    pub text: Rect,
}

/// The parts of the pill.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PillParts {
    pub plate: Rect,
    pub disc: Rect,
    pub text: Rect,
    pub dot: Rect,
    /// Previous, play/pause, next, queue.
    pub buttons: [Rect; 4],
}

/// The most the card adds between the artist and the progress bar, reference units.
const BAR_ROOM: f32 = 5.0;

impl ToolbarLayout {
    /// Whether the player is the pill in the middle of the bar.
    pub fn is_pill(&self) -> bool {
        self.theme.toolbar_player == ToolbarPlayer::Pill
    }

    /// Whether the player is off the bar (ADR-0233): it has no room and no hit area.
    pub fn player_off(&self) -> bool {
        self.theme.toolbar_player == ToolbarPlayer::Off
    }

    /// The layout with the player sized for the texts of the playing track (their widths
    /// from [`player_text_widths`]): the chip as wide as its texts up to a limit, the pill
    /// as well, in the room the bar has.
    pub fn with_player_text(mut self, text: [f32; 2]) -> Self {
        self.player_text = text;
        self.place_player();
        self
    }

    /// The layout with the popup's subtitle (artist, dot and source) this wide at the design
    /// size: it decides how many lines the popup keeps for it, and nothing in the bar.
    pub fn with_player_subtitle(mut self, width: f32) -> Self {
        self.player_subtitle = width;
        self
    }

    /// The layout with the player's size multiplier and the pill's position as shown now
    /// (they ease to the settings': see [`crate::toolbar::WidthEase`]).
    pub fn with_player_look(mut self, look: [f32; 2]) -> Self {
        let scale = if look[0] > 0.0 {
            look[0].clamp(0.5, 2.0)
        } else {
            self.theme.toolbar_player_scale
        };
        self.look = [scale, look[1].clamp(0.0, 1.0)];
        self.place_player();
        self
    }

    /// The player's size multiplier as shown.
    pub fn player_scale(&self) -> f32 {
        self.look[0]
    }

    /// The scale of the chip's and the pill's design pixels: the bar's times the player's.
    pub fn player_bar_scale(&self) -> f32 {
        self.bar_scale() * self.look[0]
    }

    /// The room the pill moves in: from the right edge of the left group to the left edge
    /// of the right one, a gap off each.
    pub(in crate::toolbar) fn pill_room(&self) -> (f32, f32) {
        let gap = self.gap;
        let (mut left, mut right) = (self.bar.x, self.bar.x + self.bar.width);
        let mut after = false;
        for slot in self.order.items() {
            match *slot {
                Slot::Split => after = true,
                Slot::Item(Target::Player) => {}
                Slot::Item(item) => {
                    if let Some(rect) = self.item(item) {
                        if after {
                            right = right.min(rect.x);
                        } else {
                            left = left.max(rect.x + rect.width);
                        }
                    }
                }
            }
        }
        let left = left + gap;
        (left, (right - gap).max(left))
    }

    /// The pill's position (0 to 1, as `general.toolbar_player_position`) that puts its
    /// left edge at `x`; the middle when the pill fills the room.
    pub fn pill_position_at(&self, x: f32) -> f32 {
        let [left, middle, right] = self.pill_places(self.player.width);
        if right <= left {
            0.5
        } else if x < middle {
            ((x - left) / (middle - left) * 0.5).clamp(0.0, 0.5)
        } else if right > middle {
            (0.5 + (x - middle) / (right - middle) * 0.5).clamp(0.5, 1.0)
        } else {
            0.5
        }
    }

    /// The left edges of a pill `width` wide at the positions 0, 0.5 and 1: the middle one is
    /// the window's, as far as the groups beside leave it (ADR-0275).
    fn pill_places(&self, width: f32) -> [f32; 3] {
        let (left, right) = self.pill_room();
        let last = (right - width).max(left);
        let middle = self.bar.x + (self.bar.width - width) / 2.0;
        [left, middle.clamp(left, last), last]
    }

    pub(in crate::toolbar) fn place_player(&mut self) {
        self.place_default();
        self.apply_free();
    }

    /// The items where the groups' order puts them, the pill at the player's default share.
    fn place_default(&mut self) {
        let text = self.player_text;
        let bar = self.player_bar_scale();
        let order = self.order;
        let gap = self.gap;
        let button = self.settings.width;
        if self.player_off() {
            self.player.width = 0.0;
            self.place_items(&order, gap);
            return;
        }
        let texts = text[0]
            + text[1]
            + if text[0] > 0.0 && text[1] > 0.0 {
                design::GAP
            } else {
                0.0
            };
        if self.is_pill() {
            self.place_items(&order, gap);
            let (left, right) = self.pill_room();
            let free = (right - left).max(0.0);
            // The plate's insets (the disc's and the buttons' 2 each) and a little slack.
            let fixed = 2.0 * design::PILL_PAD
                + 8.0
                + design::DISC
                + 3.0 * design::GAP
                + design::DOT
                + 4.0 * design::BUTTON
                + design::QUEUE_GAP;
            let natural = ((fixed + texts) * bar).min(design::PILL_MAX * bar);
            let width = natural.min(free);
            let [first, middle, last] = self.pill_places(width);
            let x = if self.look[1] < 0.5 {
                first + (middle - first) * self.look[1] * 2.0
            } else {
                middle + (last - middle) * (self.look[1] * 2.0 - 1.0)
            };
            self.player = Rect {
                x,
                width,
                ..self.player
            };
            return;
        }
        let wanted = button * self.look[0];
        let natural = if texts > 0.0 {
            (2.0 * design::CHIP_PAD + design::THUMB + 2.0 * design::GAP + design::BARS) * bar
                + texts * bar
        } else {
            wanted
        };
        self.player.width = button;
        let mut total = 0.0;
        let mut count = 0.0_f32;
        for slot in order.items() {
            if let Slot::Item(item) = *slot
                && let Some(rect) = self.item(item)
            {
                total += rect.width;
                count += 1.0;
            }
        }
        let spare = (self.bar.width - total - gap * (count - 1.0).max(0.0)).max(0.0);
        self.player.width = natural
            .min(design::CHIP_MAX * bar)
            .max(wanted)
            .min(button + spare);
        self.place_items(&order, gap);
    }

    /// The chip's parts in the player's rectangle.
    pub fn chip_parts(&self) -> ChipParts {
        self.chip_parts_in(self.player)
    }

    /// The chip's parts in `rect`, as the bar shows the item (it may be on its way).
    pub(in crate::toolbar) fn chip_parts_in(&self, rect: Rect) -> ChipParts {
        let bar = self.player_bar_scale();
        let plate = pin_plate(rect, bar);
        let pad = design::CHIP_PAD * bar;
        let gap = design::GAP * bar;
        let side = (design::THUMB * bar).min(plate.height - 2.0 * bar);
        let thumb = Rect {
            x: plate.x + pad,
            y: plate.y + (plate.height - side) / 2.0,
            width: side.min((plate.width - 2.0 * pad).max(0.0)),
            height: side,
        };
        let after = thumb.x + thumb.width + gap;
        let bars_w = design::BARS * bar;
        // Bars only when a little text fits beside them.
        let bars_fit = plate.x + plate.width - pad - (after + bars_w + gap) > 24.0 * bar;
        let bars = Rect {
            x: after,
            y: plate.y + (plate.height - bars_w) / 2.0,
            width: if bars_fit { bars_w } else { 0.0 },
            height: bars_w,
        };
        let from = if bars_fit {
            bars.x + bars_w + gap
        } else {
            after
        };
        ChipParts {
            plate,
            thumb,
            bars,
            text: Rect {
                x: from,
                y: plate.y,
                width: (plate.x + plate.width - pad - from).max(0.0),
                height: plate.height,
            },
        }
    }

    /// The pill's parts in the player's rectangle.
    pub fn pill_parts(&self) -> PillParts {
        self.pill_parts_in(self.player)
    }

    /// The pill's parts in `rect`.
    pub(in crate::toolbar) fn pill_parts_in(&self, rect: Rect) -> PillParts {
        let bar = self.player_bar_scale();
        let plate = pin_plate(rect, bar);
        let pad = design::PILL_PAD * bar;
        let gap = design::GAP * bar;
        let side = design::BUTTON * bar;
        let button_side = side.min(plate.height);
        let at = |x: f32| Rect {
            x,
            y: plate.y + (plate.height - button_side) / 2.0,
            width: button_side,
            height: button_side,
        };
        let inner_left = plate.x + pad + 2.0 * bar;
        let inner_right = plate.x + plate.width - pad - 2.0 * bar;
        let avail = (inner_right - inner_left).max(0.0);
        let queue_gap = design::QUEUE_GAP * bar;
        let dot_side = design::DOT * bar;
        let disc_side = (design::DISC * bar).min(plate.height - 2.0 * pad);
        let four = 4.0 * side + queue_gap;
        let two = 2.0 * side + queue_gap;
        // A narrow pill sheds parts, never spills over its neighbours: the texts first, then
        // the dot, then the disc and previous/next, keeping play/pause and the queue.
        let full = avail >= disc_side + 3.0 * gap + dot_side + four;
        let with_disc = avail >= disc_side + gap + four;
        let (show_dot, show_disc, show_skip) = if full {
            (true, true, true)
        } else if with_disc {
            (false, true, true)
        } else if avail >= four {
            (false, false, true)
        } else {
            (false, false, false)
        };
        let mut buttons = [Rect::default(); 4];
        let mut right = inner_right;
        if avail >= side {
            right -= side;
            buttons[3] = at(right);
            if avail >= two {
                right -= queue_gap;
                if show_skip {
                    right -= side;
                    buttons[2] = at(right);
                }
                right -= side;
                buttons[1] = at(right);
                if show_skip {
                    right -= side;
                    buttons[0] = at(right);
                }
            }
        }
        right -= gap;
        let dot = if show_dot {
            let dot = Rect {
                x: right - dot_side,
                y: plate.y + (plate.height - dot_side) / 2.0,
                width: dot_side,
                height: dot_side,
            };
            right = dot.x - gap;
            dot
        } else {
            Rect::default()
        };
        let disc = if show_disc {
            Rect {
                x: inner_left,
                y: plate.y + (plate.height - disc_side) / 2.0,
                width: disc_side,
                height: disc_side,
            }
        } else {
            Rect::default()
        };
        let from = if show_disc {
            disc.x + disc.width + gap
        } else {
            inner_left
        };
        PillParts {
            plate,
            disc,
            text: Rect {
                x: from,
                y: plate.y,
                width: if show_dot {
                    (right - from).max(0.0)
                } else {
                    0.0
                },
                height: plate.height,
            },
            dot,
            buttons,
        }
    }

    /// The popup of the player: under the button, its right edge on the button's, or under
    /// the pill, centred; within the window, `dy` down.
    pub fn player_rects(&self, dy: f32) -> PlayerRects {
        let theme = &self.theme;
        let scale = self.scale;
        let pill = self.is_pill();
        let (width, height) = if pill {
            (theme.player_pill_width, theme.player_pill_height)
        } else {
            (theme.player_width, theme.player_height)
        };
        let (width, mut height) = (width * scale, height * scale);
        let pad = theme.player_pad * scale;
        let gap = theme.toolbar_gap * scale * 2.0;
        let title_h = theme.player_title_size * scale * 1.3;
        let artist_h = theme.player_artist_size * scale * 1.3;
        let times_h = crate::theme::typography::XS * scale * 1.3;
        let bar_h = theme.player_bar_height * scale;
        let side = theme.player_button * scale;
        // How many lines the title and the subtitle take in the text column (estimated from
        // their measured widths, with room to spare), and so how tall the block is.
        let disc_side = (height - 2.0 * pad).max(0.0);
        let col_w = if pill {
            width - 3.0 * pad - disc_side
        } else {
            width - 2.0 * pad
        };
        // The header can acquire its add button when the song select opens.
        // Leave its slot clear in both views, including during a track cross-fade.
        let add_slot = super::panel_geom::design::ICON_BTN * scale * 1.1 + 4.0 * scale;
        let title_w = (col_w - add_slot).max(0.0);
        let lines = |natural: f32, size: f32, design: f32, slack: f32, avail: f32| -> f32 {
            if natural <= 0.0 || avail <= 0.0 {
                return 1.0;
            }
            (natural * size / design * slack / avail)
                .ceil()
                .clamp(1.0, 3.0)
        };
        let title_lines = lines(
            self.player_text[0],
            theme.player_title_size * scale,
            design::TITLE,
            1.1,
            title_w,
        );
        let artist_lines = lines(
            self.player_text[1].max(self.player_subtitle),
            theme.player_artist_size * scale,
            design::ARTIST,
            1.3,
            col_w,
        );
        let block = title_h * title_lines
            + artist_h * artist_lines
            + 5.0 * scale
            + bar_h
            + 4.0 * scale
            + times_h;
        // The card opens up the room under the artist where it has some to spare, without
        // growing for it.
        let bar_room = if pill {
            0.0
        } else {
            let room = height - 2.0 * pad - side - pad * 0.35;
            (room - block).clamp(0.0, BAR_ROOM * scale)
        };
        // The pill's text is centred on the disc while it fits beside it; a taller block is
        // top-aligned and the window grows downward under it (ADR-0233). The card's text
        // sits above its buttons: the window grows when it would reach the top padding.
        let tall = if pill {
            (block > disc_side).then_some(2.0 * pad + block)
        } else {
            let room = height - 2.0 * pad - side - pad * 0.35;
            (block > room).then_some(height + block - room)
        };
        if let Some(needed) = tall {
            height = height.max(needed);
        }
        let wanted = if pill {
            self.player.x + self.player.width / 2.0 - width / 2.0
        } else {
            self.player.x + self.player.width - width
        };
        let popup = Rect {
            x: wanted.clamp(0.0, (self.window[0] - width).max(0.0)),
            y: self.height() + gap + dy,
            width,
            height,
        };
        let mut buttons = [Rect::default(); 6];
        let (column_x, column_w, bottom, disc, header) = if pill {
            let side = disc_side;
            let disc = Rect {
                x: popup.x + pad,
                y: popup.y + pad,
                width: side,
                height: side,
            };
            let x = disc.x + side + pad;
            // The title, artist, bar and times, as one block of a line each, centred on
            // the disc; a longer text grows upward from it (ADR-0233).
            let bottom = if block <= side {
                disc.y + side / 2.0 + block / 2.0
            } else {
                popup.y + pad + block
            };
            (
                x,
                (popup.x + width - pad - x).max(0.0),
                bottom,
                disc,
                Rect::default(),
            )
        } else {
            let main = side * theme.player_main_button;
            let y = popup.y + height - pad - side;
            // Shuffle, previous, play, next, repeat from the left; the queue on the right.
            let mut x = popup.x + pad;
            for (i, button) in buttons.iter_mut().take(5).enumerate() {
                let w = if i == 2 { main } else { side };
                *button = Rect {
                    x,
                    y,
                    width: w,
                    height: side,
                };
                x += w + pad * 0.7;
            }
            buttons[5] = Rect {
                x: popup.x + width - pad - side,
                y,
                width: side,
                height: side,
            };
            (
                popup.x + pad,
                width - 2.0 * pad,
                y - pad * 0.35,
                Rect::default(),
                Rect {
                    x: popup.x,
                    y: popup.y,
                    width,
                    height: theme.player_header * scale,
                },
            )
        };
        let elapsed = Rect {
            x: column_x,
            y: bottom - times_h,
            width: column_w / 2.0,
            height: times_h,
        };
        let total = Rect {
            x: column_x + column_w / 2.0,
            ..elapsed
        };
        let bar = Rect {
            x: column_x,
            y: elapsed.y - 4.0 * scale - bar_h,
            width: column_w,
            height: bar_h,
        };
        let (title_rows, artist_rows) = (title_lines.max(2.0), artist_lines);
        // Room for two lines of the artist and the source, over the bar.
        let artist = Rect {
            x: column_x,
            y: bar.y - 5.0 * scale - bar_room - artist_rows * artist_h,
            width: column_w,
            height: artist_rows * artist_h,
        };
        // Room for two lines of title, the last one on the artist's.
        let title = Rect {
            x: column_x,
            y: artist.y - title_rows * title_h,
            width: title_w,
            height: title_rows * title_h,
        };
        PlayerRects {
            popup,
            header,
            disc,
            title,
            artist,
            bar,
            elapsed,
            total,
            buttons,
        }
    }

    /// The share of the track (0 ..= 1) under pointer position `x` on the progress bar.
    pub fn seek_fraction(&self, x: f32) -> f32 {
        let bar = self.player_rects(0.0).bar;
        if bar.width <= 0.0 {
            return 0.0;
        }
        ((x - bar.x) / bar.width).clamp(0.0, 1.0)
    }
}
