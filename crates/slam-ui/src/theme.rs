//! Theme tokens: the colours and sizes the screens draw with. The colours come from a
//! built-in colour scheme, the shape tokens are shared (ADR-0117); `theme.toml` loading
//! comes later (ARCHITECTURE §12).

use slam_render::Color;
use typography::units;

pub mod typography;

/// A built-in set of interface colours (ADR-0117).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColourScheme {
    Pink,
    Blue,
    Green,
    Orange,
    Mono,
    /// SLAM's violet (ADR-0210); the default for new profiles.
    #[default]
    Slam,
    // The palettes known from editors and desktops, with their own text colour.
    Gruvbox,
    TokyoNight,
    Catppuccin,
    Nord,
    Dracula,
    RosePine,
    Everforest,
}

impl ColourScheme {
    pub const ALL: [ColourScheme; 13] = [
        ColourScheme::Slam,
        ColourScheme::Pink,
        ColourScheme::Blue,
        ColourScheme::Green,
        ColourScheme::Orange,
        ColourScheme::Mono,
        ColourScheme::Gruvbox,
        ColourScheme::TokyoNight,
        ColourScheme::Catppuccin,
        ColourScheme::Nord,
        ColourScheme::Dracula,
        ColourScheme::RosePine,
        ColourScheme::Everforest,
    ];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            ColourScheme::Pink => "pink",
            ColourScheme::Blue => "blue",
            ColourScheme::Green => "green",
            ColourScheme::Orange => "orange",
            ColourScheme::Mono => "mono",
            ColourScheme::Slam => "slam",
            ColourScheme::Gruvbox => "gruvbox",
            ColourScheme::TokyoNight => "tokyo_night",
            ColourScheme::Catppuccin => "catppuccin",
            ColourScheme::Nord => "nord",
            ColourScheme::Dracula => "dracula",
            ColourScheme::RosePine => "rose_pine",
            ColourScheme::Everforest => "everforest",
        }
    }

    pub fn from_name(name: &str) -> Option<ColourScheme> {
        ColourScheme::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The localization key of the scheme's name.
    pub fn label_key(self) -> &'static str {
        match self {
            ColourScheme::Pink => "settings-general-colour-scheme-pink",
            ColourScheme::Blue => "settings-general-colour-scheme-blue",
            ColourScheme::Green => "settings-general-colour-scheme-green",
            ColourScheme::Orange => "settings-general-colour-scheme-orange",
            ColourScheme::Mono => "settings-general-colour-scheme-mono",
            ColourScheme::Slam => "settings-general-colour-scheme-slam",
            ColourScheme::Gruvbox => "settings-general-colour-scheme-gruvbox",
            ColourScheme::TokyoNight => "settings-general-colour-scheme-tokyo-night",
            ColourScheme::Catppuccin => "settings-general-colour-scheme-catppuccin",
            ColourScheme::Nord => "settings-general-colour-scheme-nord",
            ColourScheme::Dracula => "settings-general-colour-scheme-dracula",
            ColourScheme::RosePine => "settings-general-colour-scheme-rose-pine",
            ColourScheme::Everforest => "settings-general-colour-scheme-everforest",
        }
    }

    /// What a swatch of the scheme shows: a background step, the main colour, its light shade
    /// and the controls' accent.
    pub fn swatch(self) -> [Color; 4] {
        let p = self.palette();
        [p.bg[1], p.primary, p.primary_light, p.control_accent]
    }

    /// The scheme's colour tokens (ADR-0210): the background steps, the main colour and its
    /// light shade, the controls' accent and the highlight.
    fn palette(self) -> Palette {
        match self {
            ColourScheme::Pink => Palette {
                bg: [
                    hex(0x121119),
                    hex(0x18171f),
                    hex(0x1f1e28),
                    hex(0x282632),
                    hex(0x34313f),
                ],
                primary: Color::rgb(1.0, 0.4, 0.7),
                primary_light: hex(0xffb3d9),
                control_accent: hex(0xffd166),
                highlight: hex(0xff9a5c),
            },
            ColourScheme::Blue => Palette {
                bg: [
                    hex(0x0d121c),
                    hex(0x111622),
                    hex(0x18202f),
                    hex(0x202a3d),
                    hex(0x2a364d),
                ],
                primary: hex(0x4d9eff),
                primary_light: hex(0xa6ceff),
                control_accent: hex(0xff6fb8),
                highlight: hex(0xff9a5c),
            },
            ColourScheme::Green => Palette {
                bg: [
                    hex(0x0d1412),
                    hex(0x101815),
                    hex(0x16211d),
                    hex(0x1e2c27),
                    hex(0x283832),
                ],
                primary: hex(0x59d98c),
                primary_light: hex(0xace9c5),
                control_accent: hex(0x5cb8ff),
                highlight: hex(0xffd166),
            },
            ColourScheme::Orange => Palette {
                bg: [
                    hex(0x17120d),
                    hex(0x1a150f),
                    hex(0x241c15),
                    hex(0x2f251c),
                    hex(0x3c3025),
                ],
                primary: hex(0xff9438),
                primary_light: hex(0xffc999),
                control_accent: hex(0x5cb8ff),
                highlight: hex(0xffd166),
            },
            ColourScheme::Mono => Palette {
                bg: [
                    hex(0x0f0f0f),
                    hex(0x131313),
                    hex(0x1b1b1b),
                    hex(0x252525),
                    hex(0x313131),
                ],
                primary: hex(0xd9d9d9),
                primary_light: hex(0xf2f2f2),
                control_accent: hex(0xffffff),
                highlight: hex(0xff9a5c),
            },
            ColourScheme::Gruvbox => Palette {
                bg: [
                    hex(0x1d2021),
                    hex(0x242423),
                    hex(0x2e2c2a),
                    hex(0x3c3836),
                    hex(0x504945),
                ],
                primary: hex(0xfe8019),
                primary_light: hex(0xffc48a),
                control_accent: hex(0x8ec07c),
                highlight: hex(0xfabd2f),
            },
            ColourScheme::TokyoNight => Palette {
                bg: [
                    hex(0x16161e),
                    hex(0x1a1b26),
                    hex(0x1f2335),
                    hex(0x292e42),
                    hex(0x3b4261),
                ],
                primary: hex(0x7aa2f7),
                primary_light: hex(0xbccffb),
                control_accent: hex(0xbb9af7),
                highlight: hex(0xff9e64),
            },
            ColourScheme::Catppuccin => Palette {
                bg: [
                    hex(0x11111b),
                    hex(0x181825),
                    hex(0x1e1e2e),
                    hex(0x313244),
                    hex(0x45475a),
                ],
                primary: hex(0xcba6f7),
                primary_light: hex(0xe5d3fb),
                control_accent: hex(0xf5c2e7),
                highlight: hex(0xfab387),
            },
            ColourScheme::Nord => Palette {
                bg: [
                    hex(0x242933),
                    hex(0x2a2f3a),
                    hex(0x323846),
                    hex(0x3b4252),
                    hex(0x4c566a),
                ],
                primary: hex(0x88c0d0),
                primary_light: hex(0xc4e0e8),
                control_accent: hex(0xb48ead),
                highlight: hex(0xebcb8b),
            },
            ColourScheme::Dracula => Palette {
                bg: [
                    hex(0x191a21),
                    hex(0x21222c),
                    hex(0x282a36),
                    hex(0x343746),
                    hex(0x44475a),
                ],
                primary: hex(0xbd93f9),
                primary_light: hex(0xdec9fc),
                control_accent: hex(0xff79c6),
                highlight: hex(0xffb86c),
            },
            ColourScheme::RosePine => Palette {
                bg: [
                    hex(0x191724),
                    hex(0x1f1d2e),
                    hex(0x26233a),
                    hex(0x322e49),
                    hex(0x403d52),
                ],
                primary: hex(0xc4a7e7),
                primary_light: hex(0xe1d3f3),
                control_accent: hex(0xebbcba),
                highlight: hex(0xf6c177),
            },
            ColourScheme::Everforest => Palette {
                bg: [
                    hex(0x232a2e),
                    hex(0x272e33),
                    hex(0x2e383c),
                    hex(0x374145),
                    hex(0x465258),
                ],
                primary: hex(0xa7c080),
                primary_light: hex(0xd3dfbf),
                control_accent: hex(0x7fbbb3),
                highlight: hex(0xe69875),
            },
            // ADR-0210: violet with its light shade, pink for the controls, coral for matches.
            ColourScheme::Slam => Palette {
                bg: [
                    hex(0x0e0a16),
                    hex(0x140f1f),
                    hex(0x1c1529),
                    hex(0x261d36),
                    hex(0x322645),
                ],
                primary: hex(0xa46cf5),
                primary_light: hex(0xd0b4fb),
                control_accent: hex(0xff6fb8),
                highlight: hex(0xff9a5c),
            },
        }
    }

    /// The colour of the texts: white in SLAM's own schemes, the palette's in the known ones.
    fn text(self) -> Option<Color> {
        Some(match self {
            ColourScheme::Gruvbox => hex(0xfbf1c7),
            ColourScheme::TokyoNight => hex(0xd3daf8),
            ColourScheme::Catppuccin => hex(0xcdd6f4),
            ColourScheme::Nord => hex(0xeceff4),
            ColourScheme::Dracula => hex(0xf8f8f2),
            ColourScheme::RosePine => hex(0xe0def4),
            ColourScheme::Everforest => hex(0xe6dcc2),
            _ => return None,
        })
    }

    /// The main menu's buttons (play, settings, exit), after lazer's purple, grey and pink
    /// (ADR-0187): in SLAM's scheme the logo's violet and pink, in the others play takes the
    /// accent and exit a darker shade of it.
    fn menu_tints(self, p: &Palette) -> [Color; 3] {
        let settings = lighter(p.raised(), 0.22);
        if self == ColourScheme::Slam {
            return [
                Color::rgb(0.486, 0.267, 0.878),
                settings,
                Color::rgb(0.878, 0.439, 0.894),
            ];
        }
        [p.primary, settings, darker(p.primary, 0.4)]
    }

    /// The logo's colours in this scheme: its own in SLAM's, the accent's shades in the
    /// others.
    fn logo(self, accent: Color) -> LogoColours {
        if self == ColourScheme::Slam {
            return LogoColours {
                disc: [hex(0x3a2160), hex(0x160828)],
                shine: alpha(hex(0x6a3aa0), 0.45),
                ring: [hex(0xf59ae6), hex(0x7c44e0)],
                frame: [hex(0xffa3ec), hex(0xa24fe0)],
                play: [hex(0x5a2c8c), hex(0x2c1250)],
                facet: [hex(0xb65ae6), hex(0x7034c8)],
                accent: [hex(0xff9ff0), hex(0xc05ae4)],
            };
        }
        let light = lighter(accent, 0.45);
        LogoColours {
            disc: [darker(accent, 0.72), darker(accent, 0.88)],
            shine: alpha(darker(accent, 0.4), 0.45),
            ring: [light, darker(accent, 0.3)],
            frame: [light, darker(accent, 0.15)],
            play: [darker(accent, 0.55), darker(accent, 0.75)],
            facet: [accent, darker(accent, 0.3)],
            accent: [light, accent],
        }
    }
}

/// The colours of the logo's layers (ADR-0186): each runs from the first at the top to
/// the second at the bottom; the shine is a soft light on the disc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoColours {
    pub disc: [Color; 2],
    pub shine: Color,
    pub ring: [Color; 2],
    pub frame: [Color; 2],
    pub play: [Color; 2],
    pub facet: [Color; 2],
    pub accent: [Color; 2],
}

/// `colour` moved `by` towards black.
const fn darker(colour: Color, by: f32) -> Color {
    Color {
        r: colour.r * (1.0 - by),
        g: colour.g * (1.0 - by),
        b: colour.b * (1.0 - by),
        a: colour.a,
    }
}

struct Palette {
    /// The background steps, darkest first.
    bg: [Color; 5],
    primary: Color,
    primary_light: Color,
    control_accent: Color,
    highlight: Color,
}

impl Palette {
    fn background(&self) -> Color {
        self.bg[0]
    }

    /// Base of the translucent panels.
    fn panel(&self) -> Color {
        self.bg[1]
    }

    /// Base of popups: a step lighter than the panels.
    fn raised(&self) -> Color {
        self.bg[2]
    }
}

/// The colour `0xRRGGBB`.
/// The bar of the stable interface's screen before play (ADR-0320), as measured on osu!stable
/// recorded at 1920x1080: lengths are pixels at 1080 lines, from the bar's top (its line's
/// top) or the window's left, and grow with the window's height and the interface scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StableLoader {
    /// The line along the top, how tall the bar shows folded (line included) and open.
    pub line: f32,
    pub peek: f32,
    pub open: f32,
    pub line_colour: Color,
    /// The heading's two words: «Visual» in `heading_colour`, «Settings» in white, each with
    /// its top left corner and its text size.
    pub heading_colour: Color,
    pub visual_at: [f32; 2],
    pub visual_size: f32,
    pub settings_at: [f32; 2],
    pub settings_size: f32,
    /// The columns' captions: the slider's name and «Options», their top and size.
    pub caption_top: f32,
    pub caption_size: f32,
    /// The sliders: their left end, length, the line's height below the bar's top and how
    /// thick it is, the ring's size, and how far a next slider is below.
    pub slider_x: f32,
    pub slider_width: f32,
    pub slider_y: f32,
    pub slider_line: f32,
    pub knob: f32,
    pub slider_pitch: f32,
    /// The toggles: their column's left edge (and its caption's), how far a next column is,
    /// the first row's middle and how far apart rows are, three to a column; the dot's size
    /// and middle from the column's edge, and where the name starts, with its size.
    pub toggles_x: f32,
    pub toggles_column: f32,
    pub toggle_first: f32,
    pub toggle_pitch: f32,
    pub dot: f32,
    pub dot_x: f32,
    pub label_x: f32,
    pub label_size: f32,
    /// The ring of a slider and the dot of a toggle that is on; a toggle that is off is the
    /// ring alone. A row stable cannot use is a dot and words in `unavailable`.
    pub accent: Color,
    pub unavailable: Color,
}

impl StableLoader {
    /// As measured on stable.
    pub const MEASURED: StableLoader = StableLoader {
        line: 6.0,
        peek: 60.0,
        open: 338.0,
        line_colour: hex(0x004e9b),
        heading_colour: hex(0xb2d6dd),
        visual_at: [8.0, 12.0],
        visual_size: 46.0,
        settings_at: [117.0, 44.0],
        settings_size: 40.5,
        caption_top: 110.0,
        caption_size: 20.0,
        slider_x: 45.0,
        slider_width: 450.0,
        slider_y: 154.0,
        slider_line: 2.0,
        knob: 20.0,
        slider_pitch: 70.0,
        toggles_x: 588.0,
        toggles_column: 585.0,
        toggle_first: 171.0,
        toggle_pitch: 45.0,
        dot: 16.0,
        dot_x: 15.0,
        label_x: 37.0,
        label_size: 23.0,
        accent: hex(0xe6788f),
        unavailable: hex(0x808080),
    };
}

/// The settings panel of the stable interface (ADR-0320), as measured on osu!stable recorded
/// at 1920x1080 (`docs/handoff/stable-settings.md`): lengths are pixels at 1080 lines from
/// the window's left and top (the list's from where it stands unscrolled), and grow with the
/// window's height and the interface scale. A text's place is the middle of its capitals;
/// text sizes are those of SLAM's font that give the measured cap heights. The theme's
/// colours come from its scheme's palette ([`StableSettings::in_palette`]); the measured
/// ones stay in [`StableSettings::MEASURED`] to compare with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StableSettings {
    /// The weight of the texts, and of the groups' headers.
    pub weight: u16,
    pub group_weight: u16,
    /// The strip of section icons at the left edge: its width and fill; the icons' size,
    /// their middle across the strip, the first one's middle from the top and how far apart
    /// they are; how lit an icon is that is neither open nor pointed at.
    pub strip: f32,
    pub strip_fill: Color,
    pub icon: f32,
    pub icon_x: f32,
    pub first_icon: f32,
    pub icon_pitch: f32,
    pub icon_idle: f32,
    /// The bar beside the open section's icon: its left edge (it runs to the strip's edge),
    /// its height and colour.
    pub tab_bar_x: f32,
    pub tab_bar_height: f32,
    pub tab_bar: Color,
    /// The panel's right edge and the veil it lays over the scene, from the window's edge
    /// to it.
    pub panel: f32,
    pub veil: Color,
    /// The heading, centred on `head_x`: the title's middle and size, the subtitle's middle,
    /// size and colour. Both scroll away with the list.
    pub head_x: f32,
    pub title_middle: f32,
    pub title_size: f32,
    pub subtitle_middle: f32,
    pub subtitle_size: f32,
    pub subtitle: Color,
    /// The search line: the magnifier's left edge and size, the gap to the text after it,
    /// the text's size, the line's middle unscrolled and once the list has scrolled it to
    /// the top, where it stays.
    pub search_x: f32,
    pub search_glass: f32,
    pub search_gap: f32,
    pub search_size: f32,
    pub search_middle: f32,
    pub search_pinned: f32,
    /// A section's title in capitals: its right edge, size and colour, the first section's
    /// title's middle with the list unscrolled, and where a section picked in the strip
    /// lands its title's middle.
    pub section_right: f32,
    pub section_size: f32,
    pub section: Color,
    pub first_section: f32,
    pub section_landing: f32,
    /// The list's column: its left edge (the group line's and the changed bar's), where the
    /// texts start, and its right edge; rows `row_pitch` apart; the names' size and the
    /// most of the line a name takes before the control after it; the band over the row
    /// pointed at, across the panel.
    pub column: f32,
    pub text_x: f32,
    pub right: f32,
    pub row_pitch: f32,
    pub label_size: f32,
    pub name_share: f32,
    pub hover: Color,
    /// Group headers in bold capitals `group_size` big, spaced out by `group_tracking` of
    /// it; the line down the group's left: its width, colour and how far above the header's
    /// middle it starts.
    pub group_size: f32,
    pub group_tracking: f32,
    pub group_line: f32,
    pub group_line_colour: Color,
    pub group_line_over: f32,
    /// The bar left of a row changed from its default, from the column's edge: its width
    /// and colour, fading out to its right.
    pub changed_width: f32,
    pub changed: Color,
    /// Checkboxes: the ring's middle, size and stroke; where the name starts. On, the ring
    /// is filled with `accent`; off, it is a ring in `ring_off`.
    pub dot_x: f32,
    pub ring: f32,
    pub stroke: f32,
    pub check_label_x: f32,
    pub accent: Color,
    pub ring_off: Color,
    /// Sliders: the line starts `slider_gap` after the name, ends at `slider_end` and is
    /// `slider_line` thick; its ring is `knob` across; past the ring the line keeps
    /// `slider_rest` of its opacity.
    pub slider_gap: f32,
    pub slider_end: f32,
    pub slider_line: f32,
    pub knob: f32,
    pub slider_rest: f32,
    /// Dropdowns: the darker strip under the name and the value, its left and right edges,
    /// height and fill; the value `value_gap` after the name; the chevron's size and right
    /// edge.
    pub strip_left: f32,
    pub strip_right: f32,
    pub strip_height: f32,
    pub strip_colour: Color,
    pub value_gap: f32,
    pub chevron: f32,
    pub chevron_right: f32,
    /// Buttons across the column: their right edge and height; the fill of most, of the one
    /// that stands out and of a dangerous one.
    pub button_right: f32,
    pub button_height: f32,
    pub button: Color,
    pub button_primary: Color,
    pub button_danger: Color,
    /// The back button at the bottom left: its width, top, height and fill; the circled
    /// chevron's middle and size, and the word's size.
    pub back_width: f32,
    pub back_top: f32,
    pub back_height: f32,
    pub back: Color,
    pub back_icon_x: f32,
    pub back_icon: f32,
    pub back_size: f32,
}

/// The list's grid in the stable interface's settings panel, in cells of a sixth of a row
/// ([`StableSettings::row_pitch`]).
pub mod stable_cells {
    /// A row with its name and control on one line, and a line of text.
    pub const ROW: u16 = 6;
    /// A button row.
    pub const BUTTON: u16 = 7;
    /// A group's header line.
    pub const GROUP_HEAD: u16 = 6;
    /// After a group's last row.
    pub const GROUP_TAIL: u16 = 5;
    /// A section's title, over its first group's header.
    pub const SECTION_HEAD: u16 = 11;
}

impl StableSettings {
    /// As measured on stable, its colours too.
    pub const MEASURED: StableSettings = StableSettings {
        weight: typography::LIGHT,
        group_weight: typography::CAPS,
        strip: 90.0,
        strip_fill: hex(0x080808),
        icon: 32.0,
        icon_x: 43.0,
        first_icon: 177.0,
        icon_pitch: 90.0,
        icon_idle: 0.67,
        tab_bar_x: 82.0,
        tab_bar_height: 88.0,
        tab_bar: hex(0xe2708b),
        panel: 705.0,
        veil: Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.7,
        },
        head_x: 397.0,
        title_middle: 116.0,
        title_size: 44.0,
        subtitle_middle: 152.0,
        subtitle_size: 24.0,
        subtitle: hex(0xe16f8a),
        search_x: 231.0,
        search_glass: 32.0,
        search_gap: 12.0,
        search_size: 30.0,
        search_middle: 249.0,
        search_pinned: 45.0,
        section_right: 672.0,
        section_size: 45.0,
        section: hex(0x39daf8),
        first_section: 346.0,
        section_landing: 234.0,
        column: 124.0,
        text_x: 140.0,
        right: 704.0,
        row_pitch: 53.0,
        label_size: 22.0,
        name_share: 0.6,
        hover: Color {
            a: 0.9,
            ..hex(0x080808)
        },
        group_size: 26.0,
        group_tracking: 0.12,
        group_line: 2.0,
        group_line_colour: hex(0x343434),
        group_line_over: 16.0,
        changed_width: 18.0,
        changed: hex(0xfff542),
        dot_x: 153.0,
        ring: 18.0,
        stroke: 2.0,
        check_label_x: 175.0,
        accent: hex(0xe6788f),
        ring_off: hex(0xbe7687),
        slider_gap: 16.0,
        slider_end: 688.0,
        slider_line: 2.0,
        knob: 22.0,
        slider_rest: 0.6,
        strip_left: 139.0,
        strip_right: 686.0,
        strip_height: 32.0,
        strip_colour: hex(0x281420),
        value_gap: 22.0,
        chevron: 22.0,
        chevron_right: 676.0,
        button_right: 680.0,
        button_height: 36.0,
        button: hex(0x0f80a6),
        button_primary: hex(0x73a019),
        button_danger: hex(0xe73399),
        back_width: 130.0,
        back_top: 998.0,
        back_height: 62.0,
        back: hex(0xe73399),
        back_icon_x: 20.0,
        back_icon: 28.0,
        back_size: 26.0,
    };

    /// [`StableSettings::MEASURED`] in the colours of palette `p` (ADR-0320), the sizes and
    /// places kept: the panel takes SLAM's colours and follows the scheme. Stable's pink is
    /// the main colour (the open section's bar, the subtitle, the checkboxes, the sliders,
    /// the back button and the button that stands out), its titles take the main colour's
    /// light shade, the changed bar the controls' accent, the strip, the veil and the hover
    /// band the darkest background, the group line the lightest. With the Pink scheme it
    /// reads as stable's.
    fn in_palette(self, p: &Palette, danger: Color) -> StableSettings {
        let dark = darker(p.bg[0], 0.55);
        StableSettings {
            strip_fill: dark,
            tab_bar: p.primary,
            veil: alpha(p.bg[0], self.veil.a),
            subtitle: p.primary,
            section: p.primary_light,
            hover: alpha(dark, self.hover.a),
            group_line_colour: p.bg[4],
            changed: p.control_accent,
            accent: p.primary,
            ring_off: darker(p.primary.mix(p.primary_light, 0.5), 0.25),
            strip_colour: darker(p.primary, 0.84),
            button: darker(p.primary, 0.45),
            button_primary: p.primary,
            button_danger: danger,
            back: p.primary,
            ..self
        }
    }
}

const fn hex(v: u32) -> Color {
    Color {
        r: (v >> 16 & 255) as f32 / 255.0,
        g: (v >> 8 & 255) as f32 / 255.0,
        b: (v & 255) as f32 / 255.0,
        a: 1.0,
    }
}

/// `colour` moved `by` towards white.
const fn lighter(colour: Color, by: f32) -> Color {
    Color {
        r: colour.r + (1.0 - colour.r) * by,
        g: colour.g + (1.0 - colour.g) * by,
        b: colour.b + (1.0 - colour.b) * by,
        a: colour.a,
    }
}

/// `colour` at alpha `a`.
const fn alpha(colour: Color, a: f32) -> Color {
    Color { a, ..colour }
}

/// The settings panel's size against the one its reference sizes give: lazer's panel is 460
/// units wide (400 and a 60 sidebar), the reference sizes make it 560.
pub const SETTINGS_SCALE: f32 = 460.0 / 560.0;

/// The default `song_select.set_height` and `difficulty_height`: the heights the mockup's
/// cards have; the user's values scale them.
pub const SONG_SET_HEIGHT_DEFAULT: f32 = 72.0;
pub const SONG_DIFFICULTY_HEIGHT_DEFAULT: f32 = 45.0;

/// How much larger than the mockups' pixels the song select is at menu scale 1 (ADR-0237):
/// between the mockup and the settings panel's [`SETTINGS_SCALE`], as the user chose.
pub const SONG_SELECT_SCALE: f32 = 1.1;

/// The height of the window the tokens are given for: lazer's 1024x768 space.
pub const REFERENCE_HEIGHT: f32 = 768.0;

/// Corner radii in the settings panel, in its reference units (the mockups': cards 12 px,
/// controls 9, plates and chips 7, tiles and the search field 10, on a panel a tenth narrower).
pub(crate) const SETTINGS_CONTROL_RADIUS: f32 = 8.5;
pub(crate) const SETTINGS_CARD_RADIUS: f32 = 11.0;
pub(crate) const SETTINGS_PLATE_RADIUS: f32 = 6.5;
pub(crate) const SETTINGS_TILE_RADIUS: f32 = 9.5;
pub(crate) const SETTINGS_ICON_RADIUS: f32 = 8.0;

/// A drop shadow, as the mockup's `box-shadow: 0 drop blur rgba(0,0,0,alpha)`: sizes in
/// reference units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub blur: f32,
    pub drop: f32,
    pub alpha: f32,
}

impl Shadow {
    const fn px(blur: f32, drop: f32, alpha: f32) -> Shadow {
        Shadow {
            blur: units(blur),
            drop: units(drop),
            alpha,
        }
    }
}

/// The song select's sizes (ADR-0237), the mockup's pixels at 1080p converted by
/// [`typography::units`]: with the song select's theme, a window of 1080p at menu scale 1
/// draws them as the mockup has them (1 token unit = 1 / `units(1)` pixels
/// there). Colours are the theme's scheme tokens, not here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongMock {
    /// The search box: its left edge's distance from the window's right edge, the right
    /// margin, the top (the mockup's y with the 44 px toolbar in it), height, radius, side
    /// padding, text size, magnifier size and the count's size.
    pub search_reach: f32,
    pub search_right: f32,
    /// The top of the search box and of the beatmap card, the one offset from the toolbar.
    pub content_top: f32,
    pub search_height: f32,
    pub search_radius: f32,
    pub search_pad: f32,
    pub search_font: f32,
    pub search_icon: f32,
    /// The gap between the magnifier and the text, and the room the count takes.
    pub search_gap: f32,
    pub search_count_room: f32,
    pub search_count_font: f32,
    /// The filter row: the gap under the search box and between its boxes, the height,
    /// radius, padding, text size, chevron, the star range's least width, track height,
    /// handle size and text size.
    pub filter_margin: f32,
    pub filter_gap: f32,
    pub filter_height: f32,
    pub filter_radius: f32,
    pub filter_pad: f32,
    pub filter_font: f32,
    pub filter_chevron: f32,
    pub range_min: f32,
    /// The boxes' widths when their texts are the mockup's (what the update thread lays out
    /// by; the view fits them to the texts it has).
    pub filter_widths: [f32; 3],
    /// The room the star range's texts take left and right of its track.
    pub range_label: f32,
    pub range_track: f32,
    pub range_handle: f32,
    pub range_font: f32,
    pub range_pad: f32,
    /// The mockup's toolbar height: its y values include it.
    pub toolbar: f32,
    /// The least room between the toolbar and the first content.
    pub toolbar_gap: f32,
    /// The list: its top, the width of a card, the arc's base distance from the window's
    /// right edge, its curvature (per mockup pixel) and its centre's y.
    pub list_top: f32,
    pub card_width: f32,
    pub arc_reach: f32,
    pub arc_curvature: f32,
    pub arc_centre: f32,
    /// A set's plate, the open set's, a difficulty's; the gaps under them and the room under
    /// the last difficulty.
    pub set_height: f32,
    pub open_height: f32,
    /// How much taller the open set's plate is for each line its title wraps to past the
    /// first.
    pub open_extra: f32,
    pub difficulty_height: f32,
    pub set_gap: f32,
    pub open_gap: f32,
    pub difficulty_gap: f32,
    pub tail: f32,
    /// How far the open set lies left of the arc, and a difficulty.
    pub open_lift: f32,
    pub difficulty_lift: f32,
    /// A card's radius and its skew in degrees.
    pub card_radius: f32,
    pub skew_degrees: f32,
    /// How far a card's art reaches past the card on each side.
    pub art_overflow: f32,
    /// The text's distance from the card's left edge.
    pub text_left: f32,
    pub title_font: f32,
    pub open_title_font: f32,
    pub artist_font: f32,
    pub meta_font: f32,
    pub badge_font: f32,
    pub dot_width: f32,
    pub dot_height: f32,
    pub dot_gap: f32,
    pub difficulty_stripe: f32,
    pub difficulty_font: f32,
    pub difficulty_star: f32,
    pub difficulty_star_gap: f32,
    pub pp_font: f32,
    pub pill_font: f32,
    pub pill_pad_x: f32,
    pub pill_pad_y: f32,
    pub pill_radius: f32,
    /// Where the list's fade ends are: transparent up to `fade_top.0`, opaque from
    /// `fade_top.1`; opaque up to `fade_bottom.0`, transparent from `fade_bottom.1`.
    pub fade_top: [f32; 2],
    pub fade_bottom: [f32; 2],
    pub bar_right: f32,
    pub bar_width: f32,
    pub scrollbar_inset: f32,
    /// How far a card's glow and shadow reach past it.
    pub glow_reach: f32,
    /// How long the selection marker takes to fade between places, ms (scaled by the
    /// animation setting: instant when off).
    pub marker_ms: f32,
    /// Where the card text's right padding is: a set's title may reach this far from the
    /// card's right edge.
    pub text_right: f32,
    /// The room a card's text leaves to the window's right edge.
    pub text_margin: f32,
    /// Where a difficulty's name and stars start from the card's left edge, and the room its
    /// name leaves for the performance and the pill.
    pub difficulty_left: f32,
    pub difficulty_reserve: f32,
    /// The corner logo: its size, how far it reaches off the window, its ring's distance
    /// from the logo, the bars' radius, the least and longest length and their width.
    pub logo_size: f32,
    pub logo_off: f32,
    pub logo_ring: f32,
    pub bars_radius: f32,
    pub bars_min: f32,
    pub bars_span: f32,
    pub bars_width: f32,
    /// The left column: its left edge, top (with the mockup's toolbar in it) and width, and
    /// the scores card's top.
    pub info_left: f32,
    pub info_width: f32,
    pub scores_top: f32,
    /// The beatmap card (ADR-0237): padding, radius, the gaps between its rows, the chips'
    /// height, gap, padding and radius, the bars' pitch and height and the columns around
    /// them, and the text sizes.
    pub info_pad_x: f32,
    pub info_pad_top: f32,
    pub info_pad_bottom: f32,
    pub info_radius: f32,
    pub info_gap_artist: f32,
    pub info_gap_meta: f32,
    pub info_gap_chips: f32,
    pub info_gap_bars: f32,
    pub info_chip_height: f32,
    pub info_chip_gap: f32,
    pub info_chip_pad: f32,
    pub info_chip_radius: f32,
    pub info_bar_pitch: f32,
    pub info_bar_row: f32,
    pub info_label_width: f32,
    pub info_value_width: f32,
    pub info_bar_gap: f32,
    pub info_title_font: f32,
    pub info_artist_font: f32,
    pub info_detail_font: f32,
    pub info_diff_font: f32,
    pub info_mapper_font: f32,
    /// The scores card: the gap under the beatmap card, padding, the tabs' height and
    /// radius, a row's height, gap and tile, and the text sizes.
    pub scores_gap: f32,
    pub scores_pad_x: f32,
    pub scores_pad_top: f32,
    pub scores_pad_bottom: f32,
    pub scores_tab_height: f32,
    pub score_row: f32,
    pub score_row_gap: f32,
    pub score_rank: f32,
    pub score_name_font: f32,
    pub score_sub_font: f32,
    pub score_points_font: f32,
    pub score_pp_font: f32,
    pub mod_badge_font: f32,
    /// Shadows of the closed and the open card, the search box, the filter boxes, the two
    /// left cards and the footer; the glows and the outline of the open cards.
    pub shadow_card: Shadow,
    pub shadow_open: Shadow,
    pub shadow_search: [Shadow; 2],
    pub shadow_filter: [Shadow; 2],
    pub shadow_info: Shadow,
    pub shadow_scores: Shadow,
    pub shadow_footer: Shadow,
    pub glow_open: f32,
    pub glow_open_alpha: f32,
    pub glow_difficulty: f32,
    pub outline: f32,
    /// The selection marker: its distance from the card, width, the part of the card's height
    /// it leaves free at each end, and its glows; the small one is the difficulty's.
    pub marker_offset: f32,
    pub marker_width: f32,
    pub marker_inset: f32,
    pub marker_small_offset: f32,
    pub marker_small_width: f32,
    pub marker_small_inset: f32,
    pub marker_glow: f32,
    pub marker_glow_small: f32,
    pub marker_glow_pink: f32,
    /// A set card's text: the gaps under the title and the artist, after "mapped by", the
    /// rank badge's radius and padding and the dots' radius.
    pub card_gap_artist: f32,
    pub card_gap_meta: f32,
    pub card_gap_by: f32,
    pub badge_radius: f32,
    pub badge_pad_y: f32,
    pub dot_radius: f32,
    /// A difficulty row: where its name, stars, pp and pill stand.
    pub difficulty_name_top: f32,
    pub difficulty_stars_left: f32,
    pub difficulty_stars_top: f32,
    pub difficulty_pp_right: f32,
    pub difficulty_pill_top: f32,
    pub difficulty_pill_right: f32,
    pub pill_icon_gap: f32,
    /// How far a small thumbnail stands in from a skewed card's edge.
    pub thumb_nudge: f32,
    /// The beatmap card's top band, the chips' label gap and height padding, the tabs' gap,
    /// padding, inset and radii.
    pub info_band: f32,
    pub chip_label_gap: f32,
    pub chip_pad_y: f32,
    pub tab_gap: f32,
    pub tab_pad: f32,
    pub tab_item_radius: f32,
    /// A score row: its padding, radius, the gap after the tile, the mods badge's gap,
    /// padding and radius, the gap between the figures and the gap before the words.
    pub score_pad: f32,
    pub score_radius: f32,
    pub score_gap: f32,
    pub score_badge_gap: f32,
    pub score_badge_pad: f32,
    pub score_badge_pad_y: f32,
    pub score_badge_radius: f32,
    /// The footer's key chips' radius.
    pub chip_radius: f32,
    /// The range's gap between its star and number.
    pub range_gap: f32,
    /// The corner logo: its glow under it, the ring's glow and width, and the bars' base
    /// opacity and what the level adds.
    pub logo_glow: f32,
    pub logo_glow_alpha: f32,
    pub ring_width: f32,
    pub ring_alpha: f32,
    pub ring_glow: f32,
    pub ring_glow_alpha: f32,
    pub bar_alpha: f32,
    pub bar_gain: f32,
    /// How much the live amplitudes of the music are scaled up to fill the bars' range.
    pub bars_gain: f32,
    /// The footer: the bar's height, its side padding, the gap between its buttons, the
    /// buttons' height, radius, padding and text size.
    pub footer_height: f32,
    pub footer_pad: f32,
    pub footer_gap: f32,
    pub button_height: f32,
    pub button_radius: f32,
    pub button_pad: f32,
    pub button_font: f32,
    /// The key chips' text.
    pub key_font: f32,
    /// The plate of the selected mods over the Mods button (ADR-0324): its height, upper
    /// corners, side padding, the gap between what stands on it and its font.
    pub plate_height: f32,
    pub plate_radius: f32,
    pub plate_pad: f32,
    pub plate_gap: f32,
    pub plate_font: f32,
    /// The widths of the footer's Back, Random/Options and Mods buttons.
    pub footer_back_width: f32,
    pub footer_action_width: f32,
    pub footer_mods_width: f32,
    /// A score card (ADR-0237): the padding before the place number, the number's column
    /// and size, the rank letter's size and its tile's radius, and the gap between the tabs
    /// and the first card.
    pub score_pad_left: f32,
    pub score_place: f32,
    pub score_place_font: f32,
    pub score_rank_font: f32,
    pub score_tile_radius: f32,
    pub scores_list_gap: f32,
    /// The shadow of a score card under the pointer.
    pub shadow_row: Shadow,
    /// An open filter list: a row's height, the gap under its box, the padding round the
    /// rows, the card's and a row's radius, a row's side padding, the icon, the gap after
    /// it, the check mark, the text size and the card's shadow.
    pub list_pitch: f32,
    pub list_gap: f32,
    pub list_pad: f32,
    pub list_radius: f32,
    pub list_row_radius: f32,
    pub list_row_pad: f32,
    pub list_icon: f32,
    pub list_icon_gap: f32,
    pub list_check: f32,
    pub list_font: f32,
    pub shadow_list: Shadow,
    /// The menu of a listed score: its width (its rows are the filter lists').
    pub score_menu_width: f32,
    /// The card that comes up beside a listed score: the wait before it (a delay, not
    /// motion), its width, padding, radius and gap from the row, the rank's tile, the gap
    /// under the header, between boxes and above the mods' line, that line's height, a
    /// box's padding, the text sizes and the shadow.
    pub score_card_delay_ms: f32,
    pub score_card_width: f32,
    pub score_card_pad: f32,
    pub score_card_radius: f32,
    pub score_card_gap: f32,
    pub score_card_tile: f32,
    pub score_card_head_gap: f32,
    pub score_card_box_gap: f32,
    pub score_card_mods_gap: f32,
    pub score_card_mods_height: f32,
    pub score_card_box_pad_x: f32,
    pub score_card_box_pad_y: f32,
    pub score_card_score_font: f32,
    pub score_card_pp_font: f32,
    pub score_card_caption_font: f32,
    pub score_card_value_font: f32,
    pub shadow_card_hover: Shadow,
}

impl SongMock {
    pub const DEFAULT: SongMock = SongMock {
        search_reach: units(800.0),
        search_right: units(24.0),
        content_top: units(58.0),
        search_height: units(46.0),
        search_radius: units(12.0),
        search_pad: units(16.0),
        search_font: typography::BASE,
        search_icon: units(18.0),
        search_gap: units(10.0),
        search_count_room: units(96.0),
        search_count_font: typography::SM,
        filter_margin: units(8.0),
        filter_gap: units(8.0),
        filter_height: units(34.0),
        filter_radius: units(9.0),
        filter_pad: units(12.0),
        filter_font: typography::MD,
        filter_chevron: units(14.0),
        range_min: units(230.0),
        filter_widths: [units(119.0), units(130.0), units(153.0)],
        range_label: units(52.0),
        range_track: units(5.0),
        range_handle: units(14.0),
        range_font: typography::MD,
        range_pad: units(14.0),
        toolbar: units(44.0),
        toolbar_gap: units(2.0),
        list_top: units(160.0),
        card_width: units(900.0),
        arc_reach: units(770.0),
        arc_curvature: 0.00032,
        arc_centre: units(520.0),
        set_height: units(82.0),
        open_height: units(104.0),
        open_extra: units(24.0),
        difficulty_height: units(56.0),
        set_gap: units(10.0),
        open_gap: units(8.0),
        difficulty_gap: units(6.0),
        tail: units(4.0),
        open_lift: units(40.0),
        difficulty_lift: units(10.0),
        card_radius: units(12.0),
        skew_degrees: 8.0,
        art_overflow: units(40.0),
        text_left: units(34.0),
        title_font: typography::XL,
        open_title_font: typography::XL,
        artist_font: typography::BASE,
        meta_font: typography::SM,
        badge_font: typography::XS,
        dot_width: units(9.0),
        dot_height: units(14.0),
        dot_gap: units(4.0),
        difficulty_stripe: units(6.0),
        difficulty_font: typography::BASE,
        difficulty_star: units(9.0),
        difficulty_star_gap: units(3.0),
        pp_font: typography::MD,
        pill_font: typography::MD,
        pill_pad_x: units(9.0),
        pill_pad_y: units(3.0),
        pill_radius: units(7.0),
        fade_top: [units(160.0), units(196.0)],
        fade_bottom: [units(984.0), units(1016.0)],
        bar_right: units(8.0),
        bar_width: units(4.0),
        scrollbar_inset: units(16.0),
        glow_reach: units(30.0),
        marker_ms: 220.0,
        text_right: units(140.0),
        text_margin: units(24.0),
        difficulty_left: units(30.0),
        difficulty_reserve: units(300.0),
        logo_size: units(250.0),
        logo_off: units(60.0),
        logo_ring: units(16.0),
        bars_radius: units(129.0),
        bars_min: units(14.0),
        bars_span: units(95.0),
        bars_width: units(3.2),
        info_left: units(28.0),
        info_width: units(560.0),
        scores_top: units(404.0),
        info_pad_x: units(22.0),
        info_pad_top: units(22.0),
        info_pad_bottom: units(18.0),
        info_radius: units(16.0),
        info_gap_artist: units(4.0),
        info_gap_meta: units(14.0),
        info_gap_chips: units(14.0),
        info_gap_bars: units(16.0),
        info_chip_height: units(28.0),
        info_chip_gap: units(8.0),
        info_chip_pad: units(10.0),
        info_chip_radius: units(8.0),
        info_bar_pitch: units(26.0),
        info_bar_row: units(17.0),
        info_label_width: units(34.0),
        info_value_width: units(40.0),
        info_bar_gap: units(12.0),
        info_title_font: typography::XXL,
        info_artist_font: typography::LG,
        info_detail_font: typography::MD,
        info_diff_font: typography::BASE,
        info_mapper_font: typography::SM,
        scores_gap: units(16.0),
        scores_pad_x: units(14.0),
        scores_pad_top: units(14.0),
        scores_pad_bottom: units(14.0),
        scores_tab_height: units(31.5),
        score_row: units(58.0),
        score_row_gap: units(6.0),
        score_rank: units(40.0),
        score_name_font: typography::BASE,
        score_sub_font: typography::SM,
        score_points_font: units(17.0),
        score_pp_font: typography::SM,
        mod_badge_font: typography::XS,
        shadow_card: Shadow::px(22.0, 8.0, 0.45),
        shadow_open: Shadow::px(26.0, 10.0, 0.5),
        shadow_search: [Shadow::px(24.0, 8.0, 0.55), Shadow::px(6.0, 2.0, 0.4)],
        shadow_filter: [Shadow::px(18.0, 6.0, 0.5), Shadow::px(4.0, 1.0, 0.4)],
        shadow_info: Shadow::px(40.0, 14.0, 0.5),
        shadow_scores: Shadow::px(40.0, 14.0, 0.45),
        shadow_footer: Shadow::px(30.0, -10.0, 0.5),
        glow_open: units(26.0),
        glow_open_alpha: 0.45,
        glow_difficulty: units(18.0),
        outline: units(2.0),
        marker_offset: units(22.0),
        marker_width: units(7.0),
        marker_inset: 0.18,
        marker_small_offset: units(16.0),
        marker_small_width: units(5.0),
        marker_small_inset: 0.26,
        marker_glow: units(12.0),
        marker_glow_small: units(10.0),
        marker_glow_pink: units(26.0),
        card_gap_artist: units(2.0),
        card_gap_meta: units(6.0),
        card_gap_by: units(4.0),
        badge_radius: units(4.0),
        badge_pad_y: units(1.0),
        dot_radius: units(3.0),
        difficulty_name_top: units(7.0),
        difficulty_stars_left: units(32.0),
        difficulty_stars_top: units(33.0),
        difficulty_pp_right: units(230.0),
        difficulty_pill_top: units(15.0),
        difficulty_pill_right: units(150.0),
        pill_icon_gap: units(4.0),
        thumb_nudge: units(4.0),
        info_band: units(4.0),
        chip_label_gap: units(6.0),
        chip_pad_y: units(10.0),
        tab_gap: units(4.0),
        tab_pad: units(13.0),
        tab_item_radius: units(8.0),
        score_pad: units(14.0),
        score_radius: units(11.0),
        score_gap: units(13.0),
        score_badge_gap: units(6.0),
        score_badge_pad: units(5.0),
        score_badge_pad_y: units(1.0),
        score_badge_radius: units(4.0),
        chip_radius: units(4.0),
        range_gap: units(4.0),
        logo_glow: units(22.0),
        logo_glow_alpha: 0.45,
        ring_width: units(2.0),
        ring_alpha: 0.35,
        ring_glow: units(30.0),
        ring_glow_alpha: 0.35,
        bar_alpha: 0.25,
        bar_gain: 0.35,
        bars_gain: 4.0,
        footer_height: units(64.0),
        footer_pad: units(22.0),
        footer_gap: units(10.0),
        button_height: units(42.0),
        button_radius: units(10.0),
        button_pad: units(18.0),
        button_font: typography::BASE,
        key_font: typography::XS,
        plate_height: units(42.0),
        plate_radius: units(12.0),
        plate_pad: units(9.0),
        plate_gap: units(5.5),
        plate_font: units(14.2),
        footer_back_width: units(72.0),
        footer_action_width: units(144.0),
        footer_mods_width: units(144.0),
        score_pad_left: units(9.0),
        score_place: units(16.0),
        score_place_font: units(13.0),
        score_rank_font: units(17.6),
        score_tile_radius: units(9.0),
        scores_list_gap: units(10.0),
        shadow_row: Shadow::px(18.0, 6.0, 0.45),
        list_pitch: units(38.0),
        list_gap: units(8.0),
        list_pad: units(6.0),
        list_radius: units(12.0),
        list_row_radius: units(8.0),
        list_row_pad: units(12.0),
        list_icon: units(17.0),
        list_icon_gap: units(11.0),
        list_check: units(16.0),
        list_font: units(14.5),
        shadow_list: Shadow::px(36.0, 14.0, 0.6),
        score_menu_width: units(270.0),
        score_card_delay_ms: 200.0,
        score_card_width: units(400.0),
        score_card_pad: units(16.0),
        score_card_radius: units(16.0),
        score_card_gap: units(14.0),
        score_card_tile: units(52.0),
        score_card_head_gap: units(14.0),
        score_card_box_gap: units(7.0),
        score_card_mods_gap: units(13.0),
        score_card_mods_height: units(19.0),
        score_card_box_pad_x: units(10.0),
        score_card_box_pad_y: units(8.0),
        score_card_score_font: units(18.0),
        score_card_pp_font: units(20.0),
        score_card_caption_font: units(11.5),
        score_card_value_font: units(16.0),
        shadow_card_hover: Shadow::px(50.0, 20.0, 0.65),
    };
}

/// The mod select panel's sizes in the slam style (ADR-0242), the mockup's pixels at 1080p
/// (`docs/design/mockups/mods.png`) converted by [`typography::units`], read with the song
/// select's theme like [`SongMock`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModMock {
    /// The panel's top (the song's header stays seen above it), its side margin and the
    /// room under the bottom row.
    pub top: f32,
    pub margin: f32,
    pub bottom: f32,
    /// The title row: its top below the panel's top, its height, the title's size, the gap
    /// after the title and the search box's width, height and radius.
    pub title_top: f32,
    pub title_height: f32,
    pub title_font: f32,
    pub title_gap: f32,
    pub search_width: f32,
    pub search_height: f32,
    pub search_radius: f32,
    /// The effect chips right of the title row: height, radius, padding, gap, the caption's
    /// and the value's sizes.
    pub effect_height: f32,
    pub effect_radius: f32,
    pub effect_pad: f32,
    pub effect_gap: f32,
    pub effect_caption_font: f32,
    pub effect_value_font: f32,
    /// The columns' top below the panel's top, the presets column's width, the widest a
    /// mod column gets, the narrowest, and the gap between columns.
    pub columns_top: f32,
    pub preset_width: f32,
    pub column_max: f32,
    pub column_min: f32,
    pub column_gap: f32,
    /// The bar beside a column that scrolls: its width and its thumb's least height.
    pub column_scroll: [f32; 2],
    /// A column: radius, the colour bar on top, its header's height (bar included), the
    /// header's font and the padding around its tiles (sides, top, bottom).
    pub column_radius: f32,
    pub column_bar: f32,
    pub column_header: f32,
    pub column_font: f32,
    pub column_pad: f32,
    pub column_pad_top: f32,
    pub column_pad_bottom: f32,
    /// A mod tile: radius, padding (sides, top and bottom), the acronym square, the gap
    /// right of it, the gap between the text rows, the gap between tiles, and the text
    /// sizes of the acronym, name, description, multiplier and reason.
    pub tile_radius: f32,
    pub tile_pad_x: f32,
    pub tile_square: f32,
    pub tile_square_radius: f32,
    pub tile_text_gap: f32,
    pub tile_gap: f32,
    pub tile_acronym_font: f32,
    pub tile_name_font: f32,
    pub tile_desc_font: f32,
    pub tile_multiplier_font: f32,
    pub tile_reason_font: f32,
    /// The hotkey badge in the tile's corner: font, its inset from the corner, and the room
    /// it takes from the description's last line.
    pub hotkey_font: f32,
    /// The gear of a mod with settings, in the tile's top right corner.
    pub gear_size: f32,
    /// A preset row: height, the gap between rows, the name's and the chips' sizes; the
    /// "save" row's height.
    pub preset_height: f32,
    pub preset_gap: f32,
    pub preset_font: f32,
    pub preset_chip_font: f32,
    pub preset_save_height: f32,
    /// The second line of a preset with a skin (its name under the mods), and its font.
    pub preset_skin_line: f32,
    pub preset_skin_font: f32,
    /// The form that keeps the current mods as a preset, in place of the "save" row: its
    /// padding, the gap between its parts, a caption's or a line's row, the name field, the
    /// skin's two choices and the buttons.
    pub form_pad: f32,
    pub form_gap: f32,
    pub form_row: f32,
    pub form_field: f32,
    pub form_segment: f32,
    pub form_button: f32,
    /// The right-click menu of a preset: its width, padding and a row's height.
    pub menu_width: f32,
    pub menu_pad: f32,
    pub menu_row: f32,
    /// The settings of a mod: padding (sides, top, bottom), a number row's and a
    /// one-line row's height, the label's size, the toggle's size.
    pub setting_pad_x: f32,
    pub setting_pad_top: f32,
    pub setting_pad_bottom: f32,
    pub setting_number_height: f32,
    pub setting_line_height: f32,
    pub setting_font: f32,
    pub setting_toggle: [f32; 2],
    /// The window of a mod's settings beside its tile: its width, the gap to the tile and the
    /// side of its arrow (ADR-0323).
    pub popup_width: f32,
    pub popup_gap: f32,
    pub popup_arrow: f32,
    /// The plate of a number in the settings: its least width, height and corners.
    pub setting_value: [f32; 2],
    pub setting_value_radius: f32,
    /// The bottom row: height, the buttons' padding, gap and font, the key badges' font.
    pub bar_height: f32,
    pub bar_pad: f32,
    pub bar_gap: f32,
    pub bar_font: f32,
    pub bar_key_font: f32,
    /// A tile's height, the name over a few words, and the height of its acronym square.
    pub tile_height: f32,
    pub tile_square_height: f32,
    /// A column of more than [`ModMock::WIDE_ABOVE`] mods: its width with its tiles two
    /// side by side, and the gap between them.
    pub column_wide: f32,
    pub cell_gap: f32,
    /// The room left of the gear for the multiplier and the hotkey badge.
    pub tile_multiplier_width: f32,
    pub tile_key_width: f32,
    /// The panel's top corners.
    pub panel_radius: f32,
    /// The tooltip of a tile: width, padding, gap between its texts and the gap from the
    /// tile.
    pub tip_width: f32,
    pub tip_pad: f32,
    pub tip_gap: f32,
}

impl ModMock {
    /// A column of more mods than this is laid out two tiles wide, where there is room.
    pub const WIDE_ABOVE: usize = 4;

    /// The window's width, in the sizes' own units, the whole panel fits: a narrower window
    /// draws it smaller, down to [`ModMock::LEAST_FIT`] of itself.
    pub const FULL_WIDTH: f32 = units(2400.0);
    pub const LEAST_FIT: f32 = 0.7;

    pub const DEFAULT: ModMock = ModMock {
        top: units(150.0),
        margin: units(45.0),
        bottom: units(25.0),
        title_top: units(30.0),
        title_height: units(58.0),
        title_font: units(39.0),
        title_gap: units(25.0),
        search_width: units(425.0),
        search_height: units(58.0),
        search_radius: units(12.5),
        effect_height: units(67.0),
        effect_radius: units(12.5),
        effect_pad: units(19.0),
        effect_gap: units(11.0),
        effect_caption_font: units(16.0),
        effect_value_font: units(21.0),
        columns_top: units(112.0),
        preset_width: units(292.0),
        column_max: units(412.0),
        column_min: units(290.0),
        column_gap: units(22.0),
        column_scroll: [units(6.0), units(36.0)],
        column_radius: units(13.0),
        column_bar: units(4.0),
        column_header: units(54.0),
        column_font: units(20.0),
        column_pad: units(0.0),
        column_pad_top: units(0.0),
        column_pad_bottom: units(0.0),
        tile_radius: units(14.0),
        tile_pad_x: units(12.0),
        tile_square: units(55.0),
        tile_square_radius: units(11.0),
        tile_text_gap: units(16.0),
        tile_gap: units(10.0),
        tile_acronym_font: units(20.5),
        tile_name_font: units(20.5),
        tile_desc_font: units(16.0),
        tile_multiplier_font: units(17.5),
        tile_reason_font: units(15.0),
        hotkey_font: units(15.0),
        gear_size: units(32.0),
        preset_height: units(62.0),
        preset_gap: units(10.0),
        preset_font: units(20.0),
        preset_chip_font: units(14.0),
        preset_save_height: units(66.0),
        preset_skin_line: units(22.0),
        preset_skin_font: units(16.0),
        form_pad: units(13.0),
        form_gap: units(10.0),
        form_row: units(26.0),
        form_field: units(46.0),
        form_segment: units(39.0),
        form_button: units(49.0),
        menu_width: units(300.0),
        menu_pad: units(8.0),
        menu_row: units(43.0),
        setting_pad_x: units(18.0),
        setting_pad_top: units(8.0),
        setting_pad_bottom: units(15.0),
        setting_number_height: units(63.0),
        setting_line_height: units(45.0),
        setting_font: units(17.0),
        setting_toggle: [units(50.0), units(27.5)],
        popup_width: units(480.0),
        popup_gap: units(18.0),
        popup_arrow: units(18.0),
        setting_value: [units(64.0), units(27.0)],
        setting_value_radius: units(8.0),
        bar_height: units(52.0),
        bar_pad: units(22.0),
        bar_gap: units(12.0),
        bar_font: units(19.0),
        bar_key_font: units(15.0),
        tile_height: units(77.5),
        tile_square_height: units(55.0),
        column_wide: units(785.0),
        cell_gap: units(10.0),
        tile_multiplier_width: units(48.0),
        tile_key_width: units(27.0),
        panel_radius: units(22.0),
        tip_width: units(375.0),
        tip_pad: units(15.0),
        tip_gap: units(8.0),
    };
}

/// The tokens menus read. Sizes are given at [`Theme::reference_height`] and scale with the
/// window height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The song select's sizes, in the mockup's pixels (ADR-0237).
    pub song_mock: SongMock,
    /// The mod select panel's sizes, in the mockup's pixels (ADR-0242).
    pub mod_mock: ModMock,
    /// Window clear colour.
    pub background: Color,
    pub button_fill: Color,
    /// Fill of the selected or hovered button.
    pub button_hover_fill: Color,
    pub text: Color,
    /// Text of a button that cannot be used.
    pub disabled_text: Color,
    /// Window height the sizes below are given at.
    pub reference_height: f32,
    /// Font weight of body text.
    pub font_weight: u16,
    /// Font weight of titles and section headers (ADR-0167).
    pub heading_weight: u16,
    /// Weight of lazer's SemiBold texts: artists, notes, captions (ADR-0174).
    pub semibold_weight: u16,
    /// Milliseconds a newly typed character of a search takes to fade and slide in.
    pub type_in_ms: f32,
    /// Pixels (at the reference height) a newly typed character slides up from.
    pub type_slide: f32,
    /// Milliseconds the search text takes to settle after an erase.
    pub erase_pop_ms: f32,
    /// Pixels (at the reference height) the search text jumps up on an erase.
    pub erase_pop: f32,
    /// Colour of the text caret of a text field (ADR-0173).
    pub caret: Color,
    /// Width of the caret, reference px.
    pub caret_width: f32,
    /// Height of the caret as a share of the text's line height.
    pub caret_height: f32,
    /// Milliseconds the caret stays on, and then off, while the field idles.
    pub caret_blink_ms: f32,
    /// Milliseconds the caret stays solid after a key.
    pub caret_solid_ms: f32,
    /// Milliseconds one fade of the blinking caret takes (ADR-0177).
    pub caret_fade_ms: f32,
    /// Milliseconds an empty field keeps its caret after its last change (ADR-0177).
    pub caret_active_ms: f32,
    /// Width of a scrollbar's thumb at rest, reference px (ADR-0173).
    pub scrollbar_width: f32,
    /// Width of the thumb while pointed at or dragged.
    pub scrollbar_active_width: f32,
    /// Gap between the thumb and the edge of its track.
    pub scrollbar_margin: f32,
    /// The shortest the thumb gets, reference px.
    pub scrollbar_min_thumb: f32,
    /// Opacity of the thumb at rest, pointed at, dragged.
    pub scrollbar_alpha: f32,
    pub scrollbar_hover_alpha: f32,
    pub scrollbar_drag_alpha: f32,
    /// Milliseconds the thumb takes to change between those.
    pub scrollbar_fade_ms: f32,
    /// The song list's scrollbar after lazer's `Carousel.ScrollBar` (ADR-0174): the width
    /// of its track and of its thumb pointed at, reference px.
    pub song_scrollbar_width: f32,
    /// The thumb's width at rest, as a part of `song_scrollbar_width`.
    pub song_scrollbar_rest_width: f32,
    /// Time constant of the song list's thumb easing to the content's changing height (sets
    /// opening and closing under held keys), ms.
    pub song_scrollbar_ease_ms: f32,
    /// Grey levels of the thumb at rest and pointed at (lazer's gray8 and grayF).
    pub song_scrollbar_rest: f32,
    pub song_scrollbar_hover: f32,
    /// Gap above the track and below it (the logo's place in lazer), reference px.
    pub song_scrollbar_pad_top: f32,
    pub song_scrollbar_pad_bottom: f32,
    /// Width of the accent bar at the left edge of the selected settings tab (ADR-0173).
    pub settings_tab_bar_width: f32,
    /// The icon's side as a share of its tab's.
    pub settings_tab_icon_share: f32,
    /// Opacity of a settings tab's icon at rest; hovered and selected ones are fully lit.
    pub settings_tab_idle_alpha: f32,
    /// Milliseconds a tab takes to light up or dim (ease-out).
    pub settings_tab_fade_ms: f32,
    pub title_size: f32,
    pub button_text_size: f32,
    /// Text of a screen that is only a message.
    pub message_size: f32,
    pub button_width: f32,
    pub button_height: f32,
    /// Gap between two buttons.
    pub button_spacing: f32,
    /// Gap between the title and the first button.
    pub title_gap: f32,
    /// Fill of a hovered song select row.
    pub row_hover_fill: Color,
    /// Fraction of the window width the song select list takes (on the right).
    pub song_panel_ratio: f32,
    /// Backing of the song select panel, so its texts read over the beatmap background.
    pub song_panel_fill: Color,
    /// Fill of the song select search line.
    pub song_search_fill: Color,
    /// Text of the song select key hints.
    pub song_hint_text: Color,
    /// Margin around the song select panel.
    /// Gap between the toolbar and the search line, reference px (ADR-0177).
    pub song_top_gap: f32,
    pub song_margin: f32,
    /// Where the info panel's texts start from the window's left edge (lazer's
    /// `WEDGE_CONTENT_MARGIN`: corner offset 20 plus screen margin 12), reference pixels.
    pub song_wedge_content_margin: f32,
    /// Height of a set row's plate in the song list, without the gap (ADR-0149: lazer's 72).
    pub song_set_height: f32,
    /// Height of a difficulty row's plate (ADR-0149: lazer's 45).
    pub song_difficulty_height: f32,
    /// The star counter under a difficulty's name (ADR-0151, lazer's `StarCounter` at 0.4):
    /// the size of a star, the space between stars, the gap under the name and how much of
    /// the text colour an unreached star keeps, so it reads in every colour scheme.
    pub difficulty_star_size: f32,
    pub difficulty_star_spacing: f32,
    pub difficulty_star_gap: f32,
    pub difficulty_star_dim: f32,
    /// What a difficulty row shows beside its name; the setting
    /// `song_select.difficulty_info` (ADR-0151).
    pub song_difficulty_info: crate::song_select::DifficultyInfo,
    /// How long the info panel's star colour eases to a new rating, ms (lazer's 750).
    pub star_colour_ease_ms: f32,
    /// Strength of the song list's arc (ADR-0172): 1 is lazer's, 0 a straight column.
    pub song_curve: f32,
    /// Half-time of the rows' vertical easing to their places, ms (lazer's 50).
    pub song_row_ease_ms: f32,
    /// How far right a set row that is not selected starts (ADR-0149: lazer's 100).
    pub song_set_shift: f32,
    /// How far right a difficulty row that is not selected starts (ADR-0149: lazer's 50).
    pub song_difficulty_shift: f32,
    /// Milliseconds a row takes to slide to its shift (ADR-0149: lazer's 400, OutQuint).
    pub song_shift_ms: f32,
    /// Gap between two drawn song select rows (inside the pitch).
    pub song_row_gap: f32,
    /// How far difficulty rows are indented.
    pub song_indent: f32,
    /// Padding between a row's edge and its text.
    pub song_text_pad: f32,
    /// Width over height of a song row's thumbnail (ADR-0127).
    pub song_thumbnail_aspect: f32,
    /// Width over height of a full-plate thumbnail's crop: about a set plate (ADR-0174).
    pub song_thumbnail_wide_aspect: f32,
    /// Gap between a row's edge and its thumbnail.
    pub song_thumbnail_inset: f32,
    /// How long a thumbnail fades in, in milliseconds.
    pub song_thumbnail_fade_ms: f32,
    /// How long a full-plate thumbnail fades in, in milliseconds (ADR-0174; lazer: 400,
    /// out-quint).
    pub song_plate_fade_ms: f32,
    /// How bright a full-plate thumbnail is at the plate's left end and at its right end:
    /// lazer's darkening of black 0.5 on the left and 0.2 on the right, as a multiplier.
    pub song_plate_dim_left: f32,
    pub song_plate_dim_right: f32,
    /// Milliseconds a set's difficulties take to slide open (ADR-0136).
    pub song_expand_ms: f32,
    /// Size of the artist and title, and of version texts.
    pub song_title_size: f32,
    /// Size of the creator and of the hint.
    pub song_detail_size: f32,
    /// Sizes of the info panel's name, artist and other texts (ADR-0130).
    pub song_info_title_size: f32,
    pub song_info_artist_size: f32,
    pub song_info_detail_size: f32,
    /// Height of the search line.
    pub song_search_height: f32,
    /// The filter row under the search line (#456): its height, the gap to the search line
    /// and between its boxes, the sort, group and collection boxes' shares of the usable
    /// width (the star range takes the rest), the star handle's radius, the room its texts
    /// take beside the track, and the text size.
    pub song_filter_height: f32,
    pub song_filter_gap: f32,
    pub song_filter_shares: [f32; 3],
    pub song_filter_handle: f32,
    pub song_filter_label_width: f32,
    pub song_filter_size: f32,
    /// Height of the status line above the list, and its text size.
    pub song_header_height: f32,
    pub song_status_size: f32,
    /// The info panel's difficulty bars: height, and the empty part's colour.
    pub song_bar_height: f32,
    pub song_bar_track_fill: Color,
    /// Pitch of the info panel's score rows.
    pub song_score_row_height: f32,
    /// The score rows' text sizes: the total score, the captions (date and labels) and
    /// the values after the labels (ADR-0168).
    pub song_score_size: f32,
    pub song_score_caption_size: f32,
    pub song_score_value_size: f32,
    /// Score rows come in one after another (ADR-0168, lazer's `BeatmapLeaderboardWedge`):
    /// the delay before the first, the stagger between two, one row's fade and its slide
    /// from this far left.
    pub song_score_enter_delay_ms: f32,
    pub song_score_enter_stagger_ms: f32,
    pub song_score_enter_ms: f32,
    /// Width of a local score row's rank column, and how long the board takes to ease to
    /// another height (ADR-0177).
    pub song_score_rank_width: f32,
    pub song_board_ms: f32,
    pub song_score_enter_offset: f32,
    /// Width of a mod tile of the mod select panel, and the gap between its columns.
    pub mod_tile_width: f32,
    /// Height and pitch of a mod tile.
    pub mod_tile_height: f32,
    pub mod_tile_pitch: f32,
    pub mod_column_gap: f32,
    /// The colour of a score multiplier above and below 1 (lazer's `#ff6666` and `#b2ff66`);
    /// 1 itself is in the text colour (ADR-0167).
    pub mod_multiplier_up: Color,
    pub mod_multiplier_down: Color,
    /// Fill over the screen under the mod select panel: the song list stays seen under it,
    /// as in lazer (ADR-0152).
    pub mod_backdrop_fill: Color,
    /// Fill over the mod panel under the open settings of a mod (ADR-0323).
    pub mod_settings_dim: Color,
    /// A column of the mod select panel: its plate, the height of its header in the
    /// column's colour (lazer's 42) and the padding around its tiles (lazer's 7) (ADR-0152).
    pub mod_column_fill: Color,
    pub mod_column_header_height: f32,
    pub mod_column_pad: f32,
    /// How much an active mod tile darkens its column's colour (lazer's `Darken(0.3)` on the
    /// panel, stronger here so the white text reads on every colour).
    pub mod_tile_active_darken: f32,
    /// The replay toast (ADR-0154): its size, padding, accent strip, transition distance,
    /// animation durations and time on screen.
    pub toast_width: f32,
    pub toast_height: f32,
    pub toast_pad: f32,
    /// Distance a toast drops in or moves up as it leaves.
    pub toast_transition_distance: f32,
    pub toast_strip: f32,
    pub toast_in_ms: f32,
    pub toast_out_ms: f32,
    pub toast_return_ms: f32,
    pub toast_show_ms: f32,
    /// The toast's action button (a plate on its right): its size, the gap to the text it
    /// widens the toast by, and the plate's fills.
    pub toast_action_width: f32,
    pub toast_action_height: f32,
    pub toast_action_gap: f32,
    /// The check mark of a success toast: its side.
    pub toast_icon: f32,
    pub toast_action_fill: Color,
    pub toast_action_hover_fill: Color,
    /// The song select's info panel on another difficulty (ADR-0156): how long its bars and
    /// colour take to move, and its texts to fade in.
    pub song_info_transition_ms: f32,
    pub song_info_text_fade_ms: f32,
    /// The main menu's button hover, in lazer's style (ButtonSystem.cs / MainMenuButton.cs), ms.
    pub menu_hover_ms: f32,
    /// How long the lazer menu's buttons take to spread out or fold, ms.
    pub menu_expand_ms: f32,
    /// How long after the logo starts moving the lazer menu's buttons start to spread, ms.
    pub menu_expand_delay_ms: f32,
    /// The lazer menu's bar fade, ms.
    pub menu_bar_fade_ms: f32,
    /// The lazer menu's logo moving up to the bar, ms.
    pub menu_logo_open_ms: f32,
    /// The lazer menu's logo moving back to the centre, ms.
    pub menu_logo_close_ms: f32,
    /// The stable menu's logo sliding aside and the column opening (McOsu db2add20: 0.35 s), ms.
    pub menu_stable_open_ms: f32,
    /// The stable menu's column closing, ms at a fully open column.
    pub menu_stable_close_ms: f32,
    /// The stable menu's button hover, ms.
    pub menu_stable_hover_ms: f32,
    /// The logo growing under the pointer (lazer OsuLogo.cs), ms.
    pub logo_hover_ms: f32,
    /// The logo giving under a press (lazer OsuLogo.cs), ms.
    pub logo_press_ms: f32,
    /// The logo springing back after a press (lazer OsuLogo.cs), ms.
    pub logo_release_ms: f32,
    /// The logo's flash after a click (lazer OsuLogo.cs), ms.
    pub logo_click_flash_ms: f32,
    /// The side flashes fading in on a beat (lazer MenuSideFlashes.cs), ms.
    pub logo_side_fade_in_ms: f32,
    /// How long a triangle thrown out by the logo flies, ms.
    pub logo_particle_ms: f32,
    /// The stable results' pull past the top: how long it takes to reach its furthest, ms.
    pub results_overscroll_out_ms: f32,
    /// The stable results' pull past the top: how long the content then takes to spring back, ms.
    pub results_overscroll_back_ms: f32,
    /// The stable results' Back and Retry buttons' highlight, ms.
    pub results_hover_ms: f32,
    /// The stable results' scroll easing to its target, ms.
    pub results_scroll_ms: f32,
    /// How long the song select may go undrawn before its footer slides in again, ms.
    pub song_footer_away_ms: f32,
    /// The highest the columns may reach, as a part of the window height. They are as tall
    /// as their content and stand in the lower part of the window, as lazer's (ADR-0152).
    pub mod_panel_top: f32,
    /// The columns' slide from below when the panel opens and closes: lazer's 400 ms in,
    /// 200 ms out, 30 ms more for each next column, 700 px (ADR-0152).
    pub mod_panel_in_ms: f32,
    pub mod_panel_out_ms: f32,
    pub mod_column_stagger_ms: f32,
    pub mod_panel_distance: f32,
    /// The mod panel's blocks rising in as it opens, as the settings' groups do but quicker
    /// (ADR-0242): each takes `mod_wave_ms`, the next one `mod_wave_stagger_ms` later.
    pub mod_wave_ms: f32,
    pub mod_wave_stagger_ms: f32,
    /// Margin around the results screen.
    pub results_margin: f32,
    /// Size of the beatmap line on top of the results.
    pub results_title_size: f32,
    /// Size of the rank letter.
    pub results_rank_size: f32,
    /// Size of the texts of the results' rows.
    pub results_text_size: f32,
    /// Pitch of the results' rows.
    pub results_row_height: f32,
    /// Width of each of the two columns of the results.
    pub results_panel_width: f32,
    /// Gap between the two columns.
    pub results_column_gap: f32,
    /// Font weight of the stable look's header lines and of the labels of its details
    /// (regular, like stable's text; the values use `heading_weight`).
    pub results_header_weight: u16,
    /// Colour of the rank letter of a silver rank (Hidden, Flashlight).
    pub rank_silver: Color,
    /// The results screen B's entrance (ADR-0248, `storyboard-results.png`), from the
    /// screen's start: each right card rises over `results_card_ms`, the n-th
    /// `results_card_stagger_ms` after the one before, from `results_card_delay_ms`.
    pub results_card_delay_ms: f32,
    pub results_card_ms: f32,
    pub results_card_stagger_ms: f32,
    /// The accuracy ring fills and the numbers count up over `results_fill_ms`, from
    /// `results_fill_delay_ms`.
    pub results_fill_delay_ms: f32,
    pub results_fill_ms: f32,
    /// The rank letter waits and falls into the ring over `results_rank_ms`, and what the
    /// blow sets going comes to rest over `results_landing_ms` (ADR-0297).
    pub results_rank_ms: f32,
    pub results_landing_ms: f32,
    /// The miss browser opens and closes (ADR-0248).
    pub results_window_ms: f32,
    /// The play's details fade in when they arrive after the screen (ADR-0249).
    pub results_detail_ms: f32,
    /// Height of a settings widget row (toggle, slider, dropdown box, key binding box).
    pub widget_height: f32,
    /// Size of the texts inside widgets.
    pub widget_text_size: f32,
    /// Values, key plates, segmented choices and chips.
    pub value_text_size: f32,
    /// Section headings.
    pub section_text_size: f32,
    /// Extra space between adjacent letter clusters of a group heading.
    pub group_tracking: f32,
    /// Size of captions: setting names, dropdown texts, slider values, difficulty names.
    pub caption_size: f32,
    /// Size of notes: setting hints, mapper names.
    pub note_size: f32,
    /// Font weight of captions and notes.
    pub caption_weight: u16,
    /// Font width of captions and notes (100 is normal). The built-in UI font (Onest) has
    /// no width axis, so captions are kept small by size and weight (ADR-0147); fonts with
    /// a `wdth` axis narrow below 100.
    pub caption_width: u16,
    /// Padding between a widget's edge and its text.
    pub widget_pad: f32,
    /// Size of a toggle's track.
    pub widget_toggle_width: f32,
    pub widget_toggle_height: f32,
    /// Gap between a toggle's track and its knob.
    pub widget_knob_pad: f32,
    /// Thickness of a slider's track.
    pub widget_track_height: f32,
    /// Size of a slider's knob: a circle when both are equal.
    pub widget_knob_width: f32,
    pub widget_knob_height: f32,
    /// Width reserved for a slider's value text, and the gap before it.
    pub widget_value_width: f32,
    pub widget_value_gap: f32,
    /// Fill of a switched-on toggle and of the filled part of a slider.
    pub widget_accent_fill: Color,
    /// Fill of an open dropdown list.
    pub widget_popup_fill: Color,
    /// How long a toggle's knob, a slider's fill eased to a keyboard-set value and a
    /// segmented control's plate take to move (ADR-0210); scaled by the animation setting.
    pub control_slide_ms: f32,
    /// The settings controls' own motion (ADR-0210), all scaled by the animation setting:
    /// a toggle's knob slides in `toggle_ms`, stretching by `toggle_stretch` of its size
    /// mid-way (0 when reduced); the faint band under the pointed or focused row fades in
    /// `row_fade_ms`; the "changed" dot in `changed_dot_ms`.
    pub toggle_ms: f32,
    pub toggle_stretch: f32,
    pub row_fade_ms: f32,
    pub changed_dot_ms: f32,
    /// A status badge or a button's text giving way to a new one, and one turn of the icon of
    /// a button whose work is under way.
    pub status_change_ms: f32,
    pub busy_turn_ms: f32,
    /// The result counts on the settings strip's icons: they pop in over `settings_badge_ms`
    /// from `settings_badge_from` of their size (1 when reduced: a fade only), bump by
    /// `settings_badge_bump` of it when the count changes, and fade out when the search ends.
    pub settings_badge_ms: f32,
    pub settings_badge_from: f32,
    pub settings_badge_bump: f32,
    /// The unread notification badge's breathing brightness in the full animation mode.
    pub notification_badge_pulse_ms: f32,
    pub notification_badge_pulse_depth: f32,
    /// A slider's grab: the knob's ring fades in `slider_grab_ms`. On
    /// release, after `slider_chip_delay_ms`, the value chip pops by `slider_chip_pop` of its
    /// size (0 when reduced) and lights up in the accent for `slider_chip_ms`.
    pub slider_grab_ms: f32,
    pub slider_chip_delay_ms: f32,
    pub slider_chip_ms: f32,
    pub slider_chip_pop: f32,
    /// How long the glow of a restart badge flashes after its row changed.
    pub restart_flash_ms: f32,
    /// The settings list as the panel opens: each group takes `settings_wave_ms` to rise
    /// `settings_wave_rise` reference units and fade in, the next one `settings_wave_stagger_ms`
    /// later (the rise is 0 when reduced; the springy overshoot is for the full mode only).
    pub settings_wave_ms: f32,
    pub settings_wave_stagger_ms: f32,
    pub settings_wave_rise: f32,
    /// Rows that a search brings into the results fade in over `settings_results_ms`, rising
    /// `settings_results_rise` reference units (0 when reduced).
    pub settings_results_ms: f32,
    pub settings_results_rise: f32,
    /// The key bindings page sliding in over the list, and back.
    pub settings_page_ms: f32,
    /// How long a held confirm button (ADR-0210) takes to fill. Not scaled by the animation
    /// setting and not instant with the animations off: the ring shows time.
    pub hold_confirm_ms: f32,
    /// How long a released, unfinished hold takes to drain; scaled, instant with the
    /// animations off.
    pub hold_cancel_ms: f32,
    /// The size of a pressed button, as a part of its size (1 with the animations off or reduced).
    pub control_press_scale: f32,
    /// The keyboard focus ring: its width and the gap between it and the control.
    pub focus_ring_width: f32,
    pub focus_ring_gap: f32,
    /// Diameter of the dot that marks a setting changed from its default.
    pub changed_dot_size: f32,
    /// Height of a link tile and the size of its icon.
    pub link_tile_height: f32,
    pub link_tile_icon: f32,
    /// A tooltip opens after the pointer rests on its mark for `tooltip_delay_ms` (a delay,
    /// not motion: not scaled by the animation setting) and fades in or out in
    /// `tooltip_fade_ms` (scaled). Its text wraps at `tooltip_max_width`; the "?" mark is
    /// `tooltip_mark_size` across and the popup sits `tooltip_gap` from it.
    pub tooltip_delay_ms: f32,
    pub tooltip_fade_ms: f32,
    /// How long the menus' shown interface scale takes to reach a new one, ms (ADR-0230).
    pub ui_scale_ms: f32,
    pub tooltip_max_width: f32,
    pub tooltip_mark_size: f32,
    pub tooltip_gap: f32,
    /// A badge's text size, its horizontal padding (the vertical one is half of it) and the
    /// opacity of its tinted plate.
    pub badge_text_size: f32,
    pub badge_pad: f32,
    pub badge_plate_alpha: f32,
    /// The gap between a text field and its error line.
    pub text_field_error_gap: f32,
    /// How far a segmented control's selected plate is inset from its track.
    pub segmented_inset: f32,
    /// Margin around the settings screen, and the gap below its title.
    pub settings_margin: f32,
    /// Size of the settings screen's title.
    pub settings_title_size: f32,
    /// Side of a section tab, a square icon button (ADR-0165); the tab column is as wide.
    pub settings_tab_size: f32,
    /// Gap between the tabs.
    pub settings_tab_gap: f32,
    /// Pitch of the settings rows.
    pub settings_row_pitch: f32,
    /// Fraction of the content width the row labels take.
    pub settings_label_ratio: f32,
    /// Size of the "after restart" marker.
    pub settings_marker_size: f32,
    /// The settings list's grid cell: every item of the list is a whole number of cells high
    /// (ADR-0210).
    pub settings_cell: f32,
    /// Width of the strip of section icons at the settings panel's left edge.
    pub settings_strip_width: f32,
    /// Gap between the strip and the list, and between the list and the panel's right edge.
    pub settings_side: f32,
    /// Padding inside a settings card, at its sides.
    pub settings_card_pad: f32,
    /// Size of the subtitle under the settings title.
    pub settings_subtitle_size: f32,
    /// Size of the search field text and its placeholder.
    pub settings_search_size: f32,
    /// Side of the accent square behind a section header's icon.
    pub settings_section_icon: f32,
    /// Height of a settings button (ADR-0210: about 54).
    pub settings_button_height: f32,
    /// Width of the settings panel that slides in from the left (ADR-0095).
    pub settings_panel_width: f32,
    /// How far the screens under the open settings panel move to the right, as a part of
    /// the panel's width (ADR-0179): lazer's `SIDE_OVERLAY_OFFSET_RATIO`.
    pub settings_screen_shift: f32,
    /// Fill of the settings panel.
    pub settings_panel_fill: Color,
    /// Fill over the screen under the open settings panel, at full opacity once it is in.
    pub settings_dim_fill: Color,
    /// How long the settings panel slides in or out, in milliseconds.
    pub settings_panel_ms: f32,
    /// How far the head's lines and the section icons trail the panel as it opens, each a
    /// little after the one before it, in reference pixels, and that delay, ms.
    pub settings_trail: f32,
    pub settings_trail_stagger_ms: f32,
    /// How long the exit hold's window fades in, ms (ADR-0245).
    pub exit_fade_ms: f32,
    /// How long the song select's footer bar takes to slide in (ADR-0175).
    pub footer_slide_ms: f32,
    /// The footer buttons' feedback (lazer's `OsuAnimatedButton`): the hover fade, the press
    /// pop in and out, the Mods button's flash when the
    /// selection changes (milliseconds), the pop's growth (share of the button) and the
    /// flash's strength (share of the accent mixed in).
    pub footer_hover_ms: f32,
    pub footer_press_ms: f32,
    pub footer_release_ms: f32,
    pub footer_flash_ms: f32,
    /// The plate of the selected mods rising, and a mod coming on it or going.
    pub mods_plate_ms: f32,
    pub footer_pop: f32,
    pub footer_flash_mix: f32,
    /// The menus' toolbar (ADR-0168): its height, the share of a button an icon takes, the gap
    /// between its buttons, its fill, the size of its clock text, and how long a popup
    /// takes to fade in and how far it slides.
    pub toolbar_height: f32,
    pub toolbar_icon_share: f32,
    pub toolbar_chip_width: f32,
    pub toolbar_popup_width: f32,
    pub toolbar_popup_height: f32,
    /// Top, right, bottom and left margin of a floating toolbar, in reference units.
    pub toolbar_floating_margins: [f32; 4],
    pub toolbar_gap: f32,
    pub toolbar_fill: Color,
    pub toolbar_style: crate::toolbar::ToolbarStyle,
    /// How far the Fade style's gradient reaches below the bar, as a multiple of the bar's
    /// height. The visual tail only: it takes no input.
    pub toolbar_fade_length: f32,
    pub toolbar_visibility: crate::toolbar::ToolbarVisibility,
    /// The top bar stays over the results screen B (ADR-0249): the screen keeps clear of it.
    pub results_toolbar: bool,
    pub pinned_style: crate::toolbar::PinnedStyle,
    /// The music player as a button by the clock or a pill in the middle (ADR-0232).
    pub toolbar_player: crate::toolbar::ToolbarPlayer,
    /// How big the player is in the bar, 0.75 to 1.5 (ADR-0233).
    pub toolbar_player_scale: f32,
    pub toolbar_blur_radius: f32,
    pub toolbar_clock_size: f32,
    /// Every toolbar popup moves alike (ADR-0233): opening takes `toolbar_popup_open_ms`,
    /// closing `toolbar_popup_close_ms`; it grows from `toolbar_popup_scale_from` of its
    /// size about the bar's edge and slides `toolbar_popup_slide` from the bar.
    pub toolbar_popup_open_ms: f32,
    pub toolbar_popup_close_ms: f32,
    pub toolbar_popup_scale_from: f32,
    pub toolbar_popup_slide: f32,
    /// How long the toolbar takes to slide in (with the main menu after the intro, or back
    /// after the results) or out, in milliseconds (ADR-0178).
    pub toolbar_slide_ms: f32,
    /// The toolbar's music player popup (ADR-0178): its width and height, the padding
    /// inside, the sizes of the title and the artist, the progress bar's height, a
    /// button's side, and how dark the beatmap's background under the texts is, 0 to 1.
    pub player_width: f32,
    pub player_height: f32,
    pub player_pad: f32,
    /// The card's cover header, the pill's popup (width and height) and how much wider the
    /// card's play button is than the others, as a factor (ADR-0232).
    pub player_header: f32,
    pub player_pill_width: f32,
    pub player_pill_height: f32,
    pub player_main_button: f32,
    /// The pill's disc turns once in `player_disc_turn_ms` while playing.
    pub player_disc_turn_ms: f32,
    pub player_title_size: f32,
    pub player_artist_size: f32,
    pub player_bar_height: f32,
    pub player_button: f32,
    pub player_cover_dim: f32,
    /// The player popup's motion is the toolbar's (`toolbar_popup_*`); a button brightens in `player_hover_ms` and shrinks
    /// to `player_press_scale` in `player_press_ms` while pressed; the bar grows to
    /// `player_bar_hot` times its thickness under the pointer in `player_bar_ms`, its fill
    /// eases to the position in `player_fill_ms`; the texts and the play/pause icon
    /// cross-fade in `player_swap_ms`, the cover in `player_cover_ms`; the buttons' shadow is
    /// `player_button_shadow` of a panel's, 0 to 1.
    pub player_hover_ms: f32,
    pub player_press_ms: f32,
    pub player_press_scale: f32,
    pub player_bar_hot: f32,
    pub player_bar_ms: f32,
    pub player_fill_ms: f32,
    pub player_swap_ms: f32,
    pub player_cover_ms: f32,
    pub player_button_shadow: f32,
    /// The accent glow around the player popup (effects on): `player_glow_width` wide, at
    /// `player_glow_rest` of the selection glow's strength between beats and full on them;
    /// without a known beat it breathes `player_glow_breath` times a second.
    pub player_glow_width: f32,
    pub player_glow_rest: f32,
    pub player_glow_breath: f32,
    /// The player popup's outline (ADR-0233): `player_outline_width` wide in the theme's
    /// accent colour. The chip and the pill ease to a new width over `player_resize_ms`.
    pub player_outline_width: f32,
    pub player_resize_ms: f32,
    /// The queue panel (ADR-0232): it slides out of the card in `player_queue_ms`, its rows
    /// fade in top-down `player_queue_stagger_ms` apart, rows part for a dragged one in
    /// `player_part_ms`, and a removed row leaves in `player_remove_ms`.
    pub player_queue_ms: f32,
    pub player_queue_stagger_ms: f32,
    pub player_part_ms: f32,
    pub player_remove_ms: f32,
    /// The screen before play (ADR-0190, ADR-0246): play starts `loader_push_delay_ms`
    /// after it comes in at the earliest. Its card fades in over `loader_fade_ms` and grows
    /// from `loader_card_from` of its size over `loader_grow_ms`; the quick settings slide
    /// in over `loader_column_ms`; going to play, the card fades over `loader_out_ms` and
    /// both move away over twice that. While the play is prepared an arc turns around the
    /// logo once per `loader_arc_turn_ms`, and fades over `loader_arc_fade_ms` once it is.
    /// Sizes in points: the column `loader_column_width` wide, `loader_margin` from the
    /// window's edges, groups `loader_group_gap` apart with headers `loader_header` tall;
    /// a slider's row `loader_slider_row` tall, any other row `loader_toggle_row`. The
    /// card: the logo's disc `loader_logo_size` across, its centre `loader_logo_rise` above
    /// the window's middle; the title and artist `loader_title_size` and
    /// `loader_artist_size`; the CS/AR/OD/HP bars `loader_bar_width` wide, a row each
    /// `loader_bar_row` tall. Without the screen the logo is `loader_direct_logo` across
    /// in the window's middle.
    pub loader_push_delay_ms: f32,
    pub loader_fade_ms: f32,
    pub loader_grow_ms: f32,
    pub loader_card_from: f32,
    pub loader_column_ms: f32,
    pub loader_out_ms: f32,
    pub loader_column_width: f32,
    pub loader_margin: f32,
    pub loader_group_gap: f32,
    pub loader_header: f32,
    pub loader_title_size: f32,
    pub loader_artist_size: f32,
    pub loader_slider_row: f32,
    pub loader_toggle_row: f32,
    pub loader_logo_size: f32,
    pub loader_logo_rise: f32,
    pub loader_bar_width: f32,
    pub loader_bar_row: f32,
    pub loader_direct_logo: f32,
    pub loader_arc_turn_ms: f32,
    pub loader_arc_fade_ms: f32,
    /// How wide the blur of the background under the screen before play is, points
    /// (ADR-0246); the menus' own blur is [`Theme::background_blur`].
    pub loader_blur: f32,
    /// The black behind the startup intro (ADR-0114).
    pub intro_backdrop: Color,
    /// The colour scheme the colours above come from (ADR-0117).
    pub scheme: ColourScheme,
    /// The scheme's main colour, opaque (ADR-0210): fills of sliders, bars and progress,
    /// outlines of selected elements. The same as [`Theme::primary`].
    pub accent: Color,
    /// The scheme's background steps, darkest first (ADR-0210).
    pub bg: [Color; 5],
    /// The scheme's main colour and its light shade (ADR-0210).
    pub primary: Color,
    pub primary_light: Color,
    /// The controls' accent (ADR-0210): the focus ring, the "changed" dot.
    pub control_accent: Color,
    /// The highlight (ADR-0210): search matches, counters.
    pub highlight: Color,
    /// The meaning colours every scheme shares (ADR-0210).
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub info: Color,
    /// How much the interface moves (ADR-0210) and how fast: the durations of the tokens
    /// above are already scaled by [`Theme::with_animations`].
    pub animations: Animations,
    pub animation_speed: f32,
    /// Whether the keys' hints are shown next to the controls (`general.show_hotkey_hints`,
    /// ADR-0210). The key editor of the settings is not a hint.
    pub hotkey_hints: bool,
    /// Multiplies [`Theme::scale`]: the interface scale setting (ADR-0118).
    pub ui_scale: f32,
    /// Corner radius of buttons, rows and widgets (ADR-0117).
    pub button_radius: f32,
    /// Corner radius of panels.
    pub panel_radius: f32,
    /// Width of the outline of a hovered or selected element.
    pub outline_width: f32,
    /// Whether the effects are on (ADR-0123): glow, the selected card's pattern, the background's blur and motion.
    pub effects: bool,
    /// Pulses of the glow per second.
    pub effect_speed: f32,
    /// Width of the glow around a selected button, its alpha and how deep it pulses.
    pub glow_width: f32,
    pub glow_alpha: f32,
    pub glow_pulse: f32,
    /// Strength of the pattern of triangles floating up the selected beatmap card of the
    /// song select (0 to 1; ADR-0131, ADR-0210): more of them, rising faster. Nothing else
    /// but the logo has the pattern.
    pub pattern_card: f32,
    /// Layers of a button after lazer's beatmap panels (ADR-0136): the opacity at the left
    /// of the wash of its colour, of the selected card's triangles at the top, and of the
    /// selected button's brightening at the right. The fill itself is flat (ADR-0210).
    pub button_tint_alpha: f32,
    pub pattern_alpha: f32,
    pub selection_alpha: f32,
    /// Colours of the main menu's buttons, top to bottom (ADR-0136): the first is the
    /// scheme's accent.
    pub menu_button_tints: [Color; 3],
    /// Colours of the mod select's columns, as lazer colours mod types (ADR-0136, ADR-0152):
    /// difficulty reduction, difficulty increase, automation, conversion, fun. An active
    /// mod's tile washes and is outlined in its column's colour.
    pub mod_column_tints: [Color; crate::song_select::mod_select::COLUMN_KINDS],
    /// How strong a difficulty row's glow in its star colour is, as a part of the accent
    /// glow's alpha (ADR-0131).
    pub difficulty_glow_scale: f32,
    /// Height of the star-rating pill, as a part of the row's text height, and its
    /// horizontal padding.
    pub star_pill_pad: f32,
    /// The star drawn before the rating in the pill (ADR-0136): its size and the gap after it.
    pub star_icon_size: f32,
    pub star_icon_gap: f32,
    /// The info panels on the left of song select, after lazer's wedges (ADR-0136): the
    /// widest they get, their corner radius and how much of the fill's opacity is left at
    /// their right edge.
    pub song_info_width: f32,
    /// Extra width per unit of aspect ratio past 2:1, as a part of `song_info_width`
    /// (ADR-0168: lazer's `max(0, aspect - 2) * 100` on 700).
    pub song_info_widescreen_bonus: f32,
    /// The user's multipliers of the info panel's width and height (0.5 ..= 1.5), and
    /// whether the panel's width follows its texts instead (ADR-0168).
    pub song_info_width_mult: f32,
    pub song_info_height_mult: f32,
    pub song_info_auto_width: bool,
    pub wedge_radius: f32,
    pub wedge_fade: f32,
    /// Size of one difficulty dot on a set row and the gap between two.
    pub difficulty_dot_size: f32,
    pub difficulty_dot_gap: f32,
    /// How far the main menu's background zooms in and back, as a part of its size, and
    /// the seconds of one such drift (ADR-0123).
    pub background_motion: f32,
    pub background_motion_seconds: f32,
    /// Parallax (ADR-0132): how far the background and the main menu's buttons shift with
    /// the pointer, as a part of half the window at full strength, and the seconds the
    /// shift takes to close half the distance to the pointer.
    pub parallax_background: f32,
    pub parallax_menu: f32,
    pub parallax_half_life: f32,
    /// Blur of the menus' background, in pixels of the window (ADR-0123).
    pub background_blur: f32,
    /// Dim over the main menu's background (ADR-0119), 0 to 1.
    pub menu_background_dim: f32,
    /// The main menu's lazer-style buttons (ADR-0186, lazer's `ButtonSystem` colours), in
    /// `MenuItem::ALL` order (play, settings, exit), and the bar behind them.
    pub menu_lazer_tints: [Color; 3],
    /// The logo's colours, from the scheme (ADR-0186).
    pub logo: LogoColours,
    pub menu_bar_fill: Color,
    /// lazer's button content: the icon's side and the label's size, in reference pixels.
    pub menu_lazer_icon_size: f32,
    pub menu_lazer_label_size: f32,
    /// The two colours of the triangles the menu's logo throws out on the beat (ADR-0186).
    pub menu_particle_colours: [Color; 2],
    /// The side flashes on the beat (lazer's `MenuSideFlashes`): colour at the edge.
    pub menu_side_flash: Color,
    /// Backing of the main menu's title and buttons, so they read over the background.
    pub menu_panel_fill: Color,
    /// Margin of that backing around them.
    pub menu_panel_pad: f32,
    /// SLAM's menu cursor (ADR-0124, ADR-0128): its height in reference pixels, the fill,
    /// the outline's colour and width (a part of the height), and the tilt of its silhouette.
    pub cursor_size: f32,
    pub cursor_fill: Color,
    pub cursor_outline_colour: Color,
    pub cursor_outline: f32,
    pub cursor_tilt_degrees: f32,
    /// Press, as the lazer menu cursor: the scale it shrinks to, the milliseconds the shrink
    /// and the way back take, and the fade of the accent glow that comes with it.
    pub cursor_press_scale: f32,
    pub cursor_press_in_ms: f32,
    pub cursor_press_out_ms: f32,
    pub cursor_glow_in_ms: f32,
    pub cursor_glow_out_ms: f32,
    /// Drag rotation (right button): milliseconds of a turn towards the drag, the base of
    /// the way back (it grows with the angle), the distance the drag must reach before it
    /// turns the cursor, and the one from which its centre starts to follow (reference
    /// pixels).
    pub cursor_rotate_ms: f32,
    pub cursor_rotate_back_ms: f32,
    pub cursor_drag_start: f32,
    pub cursor_drag_float: f32,
    /// SLAM's gameplay cursor (ADR-0128, lazer's `OsuCursor`): its diameter in osu!pixels,
    /// the widths of the outer and the inner ring (parts of the diameter), the opacity of
    /// the accent fill and of the inner ring, the centre dot's size (a part of the diameter)
    /// and the width of the glow around it in osu!pixels.
    pub cursor_gameplay_size: f32,
    pub cursor_ring: f32,
    pub cursor_inner_ring: f32,
    pub cursor_ring_fill_alpha: f32,
    pub cursor_inner_ring_alpha: f32,
    pub cursor_dot: f32,
    pub cursor_gameplay_glow: f32,
    /// Strength of the shadows under buttons, rows and panels (ADR-0136), 0 to 2: 0 draws
    /// none. The shadow's opacity, softness (reference pixels) and drop (reference pixels)
    /// at strength 1.
    pub shadow: f32,
    pub shadow_alpha: f32,
    pub shadow_radius: f32,
    pub shadow_offset: f32,
    /// The soft shadow of light text and icons (ADR-0210), see [`Theme::text_shadow`]: its
    /// opacity at shadow strength 1 and its drop in reference pixels.
    pub text_shadow_alpha: f32,
    pub text_shadow_offset: f32,
    /// Which extras SLAM's menu cursor shows (ADR-0136).
    pub cursor_fx: CursorFx,
    /// The spin about the long axis: milliseconds of rest before it starts, of one turn,
    /// and of the way back to face front once the pointer moves.
    pub cursor_spin_delay_ms: f32,
    pub cursor_spin_period_ms: f32,
    pub cursor_spin_back_ms: f32,
    /// The trail: reference pixels between its positions, milliseconds each lasts, its
    /// opacity at the start.
    pub cursor_trail_spacing: f32,
    pub cursor_trail_ms: f32,
    pub cursor_trail_alpha: f32,
    /// The ring of a press: milliseconds, its final size (a part of the pointer's height),
    /// its opacity at the start.
    pub cursor_ripple_ms: f32,
    pub cursor_ripple_size: f32,
    pub cursor_ripple_alpha: f32,
    /// The volume overlay (ADR-0145): diameters of the master meter's ring and of the
    /// others' (reference pixels), the padding of a meter's card, the gap between cards and
    /// their margin from the edge, the label and value text sizes in reference units,
    /// the gauges' thickness as parts of the ring's diameter: the arc's
    /// stroke, the column's width, the bar's height; the track's opacity.
    pub volume_ring_master: f32,
    pub volume_ring: f32,
    pub volume_card_pad: f32,
    pub volume_gap: f32,
    pub volume_margin: f32,
    pub volume_label_size: f32,
    pub volume_value_size: f32,
    pub volume_stroke: f32,
    pub volume_column: f32,
    pub volume_bar: f32,
    pub volume_track_alpha: f32,
    /// The shade behind the meters, from the edge (`volume_backdrop` there, clear at
    /// `volume_backdrop_depth` reference pixels inwards).
    pub volume_backdrop: Color,
    pub volume_backdrop_depth: f32,
    /// Milliseconds of the slide in (OutBack) and out (OutCubic), of the value catching up
    /// (OutQuint) and of a meter's selection (OutExpo), and the scale of the selected one.
    pub volume_in_ms: f32,
    pub volume_out_ms: f32,
    pub volume_value_ms: f32,
    pub volume_select_ms: f32,
    pub volume_select_scale: f32,
    /// The meters' colours in [`crate::volume::Meter::ALL`] order: the master's is the
    /// scheme's accent.
    pub volume_tints: [Color; 4],
    pub volume_muted_tint: Color,
    /// Sparks of a change: milliseconds one lives at most, its speed (reference pixels per
    /// second) and size (reference pixels) at most, and how many a full-strength burst sends.
    pub volume_spark_ms: f32,
    pub volume_spark_speed: f32,
    pub volume_spark_size: f32,
    pub volume_sparks: u32,
    /// The quick settings of the screen before play. A card folds and unfolds over
    /// `loader_fold_ms`, each of its rows fading in `loader_fold_stagger` of the way after
    /// the one above. A card not pointed at is `loader_card_idle`, and turns into its full
    /// fill over `loader_card_fade_ms`. The line saying that the start is paused fades
    /// over `loader_held_fade_ms`; after what held the start is left, play waits
    /// `loader_resume_ms` more (lazer's 500 ms before it pushes the player).
    pub loader_fold_ms: f32,
    pub loader_fold_stagger: f32,
    pub loader_card_idle: Color,
    pub loader_card_fade_ms: f32,
    pub loader_held_fade_ms: f32,
    pub loader_resume_ms: f32,
    /// The offset card's button under the beatmap offset, `loader_offset_gap` below the
    /// slider and `loader_offset_button` tall, its line `loader_offset_line` a line; the
    /// wheel scrolls a column that does not fit by `loader_scroll_step`. Points.
    pub loader_offset_gap: f32,
    pub loader_offset_button: f32,
    pub loader_offset_line: f32,
    pub loader_scroll_step: f32,
    /// The screen before play in stable's interface (ADR-0320, after g0v0's
    /// `LegacyPlayerLoaderOverlay`): a bar along the bottom laid out as `loader_stable`, on
    /// `loader_stable_fill`. It rises over `loader_stable_in_ms` and stays open
    /// `loader_stable_hold_ms`; then it shows only its top until the pointer, moved
    /// `loader_stable_move` points since the screen came, goes down to it: it opens over
    /// `loader_stable_in_ms` and falls back, bouncing, over `loader_stable_out_ms`. A loading
    /// ring `loader_stable_spinner` points across turns in the middle once per
    /// `loader_stable_spinner_turn_ms`, shown only when the play takes longer than
    /// `loader_stable_spinner_delay_ms`, fading in over `loader_stable_spinner_fade_ms`.
    pub loader_stable: StableLoader,
    pub loader_stable_fill: Color,
    pub loader_stable_in_ms: f32,
    pub loader_stable_out_ms: f32,
    pub loader_stable_hold_ms: f32,
    pub loader_stable_move: f32,
    pub loader_stable_spinner: f32,
    pub loader_stable_spinner_turn_ms: f32,
    pub loader_stable_spinner_delay_ms: f32,
    pub loader_stable_spinner_fade_ms: f32,
    /// The interface in stable's style (`general.ui_style = stable`, ADR-0320): the
    /// screens without a setting of their own take their stable layout. The settings panel
    /// is laid out as `settings_stable`.
    pub ui_stable: bool,
    pub settings_stable: StableSettings,
    /// The window of a skin change ([`crate::skin_osd`]): it fades in over
    /// `skin_osd_in_ms` rising `skin_osd_rise`, stays `skin_osd_hold_ms` from the last
    /// press and goes over `skin_osd_out_ms`; a new name takes the old one's place over
    /// `skin_osd_slide_ms`. `skin_osd_width` by `skin_osd_height` points, more when its names
    /// wrap, corners round or `skin_osd_radius` at most, filled with the panel's background
    /// at `skin_osd_alpha`.
    pub skin_osd_in_ms: f32,
    pub skin_osd_hold_ms: f32,
    pub skin_osd_out_ms: f32,
    pub skin_osd_slide_ms: f32,
    pub skin_osd_rise: f32,
    pub skin_osd_width: f32,
    pub skin_osd_height: f32,
    pub skin_osd_radius: f32,
    pub skin_osd_alpha: f32,
    pub skin_osd_name_size: f32,
    /// The neighbours' names.
    pub skin_osd_side_size: f32,
    /// The main menu's tile of links: a link has `menu_links_period_ms`, the next takes
    /// its place over `menu_links_slide_ms`; under the pointer the tile lifts
    /// `menu_links_lift` over `menu_links_hover_ms`, and its faint logo goes round once
    /// per `menu_links_drift_ms`.
    pub menu_links_period_ms: f32,
    pub menu_links_slide_ms: f32,
    pub menu_links_hover_ms: f32,
    pub menu_links_drift_ms: f32,
    pub menu_links_lift: f32,
    /// The line of key hints fades in over this when what it says changes.
    pub key_hints_fade_ms: f32,
    /// The mod panel's motion: the effect chips' numbers counting to new values and their
    /// pulse, and the settings of a mod opening, closing and gliding to another tile.
    pub mod_effect_ms: f32,
    pub mod_effect_pulse_ms: f32,
    pub mod_settings_ms: f32,
    /// The mod panel's columns scrolling to the other page (ADR-0300).
    pub mod_page_ms: f32,
    /// How quickly a scrolled column of the mod panel follows the wheel.
    pub mod_scroll_ms: f32,
    /// A mod tile\'s tooltip: how long it fades in, glides on to another tile or fades away,
    /// ms, and how far below its place it starts, mockup units.
    pub mod_tip_ms: f32,
    pub mod_tip_rise: f32,
    /// How far below its place a block of the mod panel starts its rise, reference units.
    pub mod_wave_rise: f32,
    /// The notices (the toast and the notification centre): the detail and the faint inks,
    /// the soft shadows of the toast, the centre's cards and its panel, and the change of
    /// category.
    pub notice_detail: Color,
    pub notice_faint: Color,
    pub notice_toast_shadow: Shadow,
    pub notice_card_shadow: Shadow,
    pub notice_panel_shadow: Shadow,
    pub notification_switch_ms: f32,
    /// The practice bar's way between its line and the whole bar (ADR-0262).
    pub practice_bar_ms: f32,
}

/// The extras of SLAM's menu cursor, each switched in the settings (ADR-0136).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorFx {
    /// Turns towards a drag, as lazer's `CursorRotation`.
    pub rotate: bool,
    /// Spins about its own long axis while the pointer rests.
    pub spin: bool,
    /// Leaves a fading trail of itself behind a moving pointer.
    pub trail: bool,
    /// Sends a ring out from the tip at each press.
    pub ripple: bool,
}

impl Default for CursorFx {
    fn default() -> Self {
        CursorFx {
            rotate: true,
            spin: false,
            trail: true,
            ripple: true,
        }
    }
}

/// How much the interface moves (ADR-0210, `general.animations`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Animations {
    /// All of it.
    #[default]
    Full,
    /// No springs, slides or parallax: only short fades.
    Reduced,
    /// At once. Loading indicators and hold rings still move: they show time and state.
    Off,
}

impl Animations {
    pub const ALL: [Animations; 3] = [Animations::Full, Animations::Reduced, Animations::Off];

    /// The name in settings files.
    pub fn name(self) -> &'static str {
        match self {
            Animations::Full => "full",
            Animations::Reduced => "reduced",
            Animations::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Option<Animations> {
        Animations::ALL.into_iter().find(|a| a.name() == name)
    }

    /// The localization key of the mode's name.
    pub fn label_key(self) -> &'static str {
        match self {
            Animations::Full => "settings-option-animations-full",
            Animations::Reduced => "settings-option-animations-reduced",
            Animations::Off => "settings-option-animations-off",
        }
    }
}

/// Range of the animation speed setting (ADR-0210).
pub const ANIMATION_SPEED_RANGE: (f32, f32) = (0.5, 2.0);

/// What an animation of the interface lasts with the animations off: short enough to be at
/// once, not zero, so progress (`elapsed / length`) stays a number.
pub const INSTANT_MS: f32 = 1e-3;

/// Range of the interface scale settings (ADR-0118).
pub const UI_SCALE_RANGE: (f32, f32) = (0.75, 1.5);

impl Default for Theme {
    fn default() -> Theme {
        Theme::new(ColourScheme::default(), 1.0)
    }
}

impl Theme {
    /// The caption face at layout scale `scale` (window height over the reference height).
    pub(crate) fn caption_face(&self, scale: f32) -> crate::menu::view::Face {
        crate::menu::view::Face {
            size: self.caption_size * scale,
            weight: self.caption_weight,
            width: self.caption_width,
        }
    }

    /// The heading face at `size` pixels: titles and section headers (ADR-0167).
    pub(crate) fn heading_face(&self, size: f32) -> crate::menu::view::Face {
        crate::menu::view::Face {
            size,
            weight: self.heading_weight,
            width: slam_text::NORMAL_WIDTH,
        }
    }

    /// The regular face at `size` pixels: lazer's Regular texts (ADR-0174).
    pub(crate) fn regular_face(&self, size: f32) -> crate::menu::view::Face {
        crate::menu::view::Face {
            size,
            weight: self.font_weight,
            width: slam_text::NORMAL_WIDTH,
        }
    }

    /// The semibold face at `size` pixels: lazer's SemiBold texts (ADR-0174).
    pub(crate) fn semibold_face(&self, size: f32) -> crate::menu::view::Face {
        crate::menu::view::Face {
            size,
            weight: self.semibold_weight,
            width: slam_text::NORMAL_WIDTH,
        }
    }

    /// The value in a control at layout scale `scale`.
    pub(crate) fn value_face(&self, scale: f32) -> crate::menu::view::Face {
        self.regular_face(self.value_text_size * scale)
    }

    /// The note face at layout scale `scale`.
    pub(crate) fn note_face(&self, scale: f32) -> crate::menu::view::Face {
        crate::menu::view::Face {
            size: self.note_size * scale,
            ..self.caption_face(scale)
        }
    }

    /// How much taller or shorter than the mockup's the song list's set cards are: the user's
    /// `song_select.set_height` against its default of 72 (ADR-0237).
    pub fn song_set_factor(&self) -> f32 {
        (self.song_set_height / SONG_SET_HEIGHT_DEFAULT).max(0.1)
    }

    /// The same for the difficulty rows (`song_select.difficulty_height`, 45 by default).
    pub fn song_difficulty_factor(&self) -> f32 {
        (self.song_difficulty_height / SONG_DIFFICULTY_HEIGHT_DEFAULT).max(0.1)
    }

    /// The theme the song select lays out and draws with (ADR-0237): its reference sizes are
    /// the mockups' pixels at 1080p, taken [`SONG_SELECT_SCALE`] larger, so that at menu
    /// scale 1 on a 1080p window every size is a tenth over the mockup's. Idempotent.
    pub fn song_select(&self) -> Theme {
        Theme {
            reference_height: REFERENCE_HEIGHT / SONG_SELECT_SCALE,
            // The list's scrollbar is the mockup's: 4 px, a dim thumb on a faint track.
            song_scrollbar_width: self.song_mock.bar_width,
            song_scrollbar_rest_width: 1.0,
            song_scrollbar_rest: 0.42,
            song_scrollbar_hover: 0.7,
            ..*self
        }
    }

    /// The theme the settings panel draws with (ADR-0210): its panel is the lowest step of
    /// the background, its cards the next one (`bg[1]`), and everything a card holds (buttons,
    /// dropdowns, key plates, the slider's value, tiles) a step clearly above the cards, so
    /// the ladder the widgets read as `bg[2]`, `bg[3]` is moved up by one step; their idle
    /// and hover fills follow it.
    pub fn settings(&self) -> Theme {
        let bg = [
            self.bg[0],
            self.bg[1],
            self.bg[3],
            self.bg[4],
            lighter(self.bg[4], 0.06),
        ];
        Theme {
            // The panel is laid out at [`SETTINGS_SCALE`] of the size the tokens give the
            // other screens: at menu scale 1 it is as wide as lazer's, 460 units of its
            // 1024x768 space, every size in it keeping its share.
            reference_height: self.reference_height / SETTINGS_SCALE,
            // The panel has its own optical sizes, expressed on the menu's grid.
            widget_text_size: typography::settings::TILE_TITLE / SETTINGS_SCALE,
            value_text_size: typography::settings::VALUE / SETTINGS_SCALE,
            section_text_size: typography::settings::SECTION / SETTINGS_SCALE,
            group_tracking: self.group_tracking / SETTINGS_SCALE,
            caption_size: typography::settings::BODY / SETTINGS_SCALE,
            note_size: typography::settings::SMALL / SETTINGS_SCALE,
            badge_text_size: typography::settings::BADGE / SETTINGS_SCALE,
            settings_title_size: typography::settings::TITLE / SETTINGS_SCALE,
            settings_subtitle_size: typography::settings::SUBTITLE / SETTINGS_SCALE,
            settings_search_size: typography::settings::SEARCH / SETTINGS_SCALE,
            button_text_size: typography::settings::BODY / SETTINGS_SCALE,
            bg,
            button_fill: alpha(bg[2], 1.0),
            button_hover_fill: alpha(bg[3], 1.0),
            // The keys' focus, the tiles' outline and the like take the colour the toggles
            // and sliders are filled with, not the scheme's second accent.
            control_accent: self.primary,
            // Controls' corners, as the mockups': cards, plates and the rest have their own.
            button_radius: SETTINGS_CONTROL_RADIUS,
            // The slider's value sits in a chip of at least this width, a gap from the track.
            widget_value_width: 78.0,
            widget_value_gap: 14.0,
            // The title and hint are stacked beside the square icon.
            link_tile_icon: 34.0,
            link_tile_height: 64.0,
            ..*self
        }
    }

    /// `ui_scale` held to [`UI_SCALE_RANGE`]; not a number means 1.
    pub fn clamp_ui_scale(ui_scale: f32) -> f32 {
        if ui_scale.is_finite() {
            ui_scale.clamp(UI_SCALE_RANGE.0, UI_SCALE_RANGE.1)
        } else {
            1.0
        }
    }

    /// Takes another interface scale (ADR-0230), clamped as [`Theme::new`] does. Returns
    /// whether it differs from the one in force.
    pub fn set_ui_scale(&mut self, ui_scale: f32) -> bool {
        let ui_scale = Theme::clamp_ui_scale(ui_scale);
        let changed = ui_scale != self.ui_scale;
        self.ui_scale = ui_scale;
        changed
    }

    /// The theme in `scheme`'s colours at interface scale `ui_scale` (clamped to
    /// [`UI_SCALE_RANGE`]).
    pub fn new(scheme: ColourScheme, ui_scale: f32) -> Theme {
        let p = scheme.palette();
        let ui_scale = Theme::clamp_ui_scale(ui_scale);
        // The meaning colours are the same in every scheme.
        let (success, warning, error, info) =
            (hex(0x5ad68c), hex(0xffc94d), hex(0xff5c6c), hex(0x5cb8ff));
        Theme {
            song_mock: SongMock::DEFAULT,
            mod_mock: ModMock::DEFAULT,
            background: p.background(),
            // Dense enough to read over a beatmap background (ADR-0119).
            button_fill: alpha(p.raised(), 0.78),
            // A step lighter than the idle fill, not the accent: the accent is the selected
            // button's wash and outline (ADR-0136).
            button_hover_fill: alpha(lighter(p.raised(), 0.10), 0.85),
            text: scheme.text().unwrap_or(Color::WHITE),
            disabled_text: alpha(scheme.text().unwrap_or(Color::WHITE), 0.35),
            reference_height: REFERENCE_HEIGHT,
            font_weight: typography::BODY,
            heading_weight: typography::STRONG,
            semibold_weight: typography::STRONG,
            type_in_ms: 120.0,
            type_slide: 5.0,
            erase_pop_ms: 140.0,
            erase_pop: 3.0,
            caret: Color {
                a: 0.6,
                ..scheme.text().unwrap_or(Color::WHITE)
            },
            caret_width: 1.25,
            caret_height: 0.8,
            caret_fade_ms: 150.0,
            caret_active_ms: 3000.0,
            caret_blink_ms: 530.0,
            caret_solid_ms: 500.0,
            scrollbar_width: 4.0,
            scrollbar_active_width: 7.0,
            scrollbar_margin: 2.0,
            scrollbar_min_thumb: 24.0,
            scrollbar_alpha: 0.22,
            scrollbar_hover_alpha: 0.42,
            scrollbar_drag_alpha: 0.65,
            scrollbar_fade_ms: 200.0,
            song_scrollbar_width: 10.0,
            song_scrollbar_rest_width: 0.5,
            song_scrollbar_ease_ms: 90.0,
            song_scrollbar_rest: 0.533,
            song_scrollbar_hover: 0.941,
            song_scrollbar_pad_top: 5.0,
            song_scrollbar_pad_bottom: 70.0,
            settings_tab_bar_width: 3.0,
            settings_tab_icon_share: 0.5,
            settings_tab_idle_alpha: 0.5,
            settings_tab_fade_ms: 200.0,
            title_size: typography::XXXL,
            button_text_size: typography::BASE,
            message_size: typography::XL,
            button_width: 320.0,
            button_height: 56.0,
            button_spacing: 12.0,
            title_gap: 48.0,
            row_hover_fill: Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.18,
            },
            song_panel_ratio: 0.375,
            song_panel_fill: alpha(p.panel(), 0.78),
            song_search_fill: Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.16,
            },
            song_hint_text: Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.7,
            },
            song_top_gap: 5.0,
            song_margin: 24.0,
            song_wedge_content_margin: 32.0,
            song_set_height: 72.0,
            song_difficulty_height: 45.0,
            song_difficulty_info: crate::song_select::DifficultyInfo::Stars,
            difficulty_star_size: 10.0,
            difficulty_star_spacing: 2.0,
            difficulty_star_gap: 3.0,
            difficulty_star_dim: 0.2,
            star_colour_ease_ms: 750.0,
            song_curve: 1.0,
            song_row_ease_ms: 50.0,
            song_set_shift: units(40.0),
            song_difficulty_shift: 0.0,
            song_shift_ms: 400.0,
            song_row_gap: 3.0,
            song_indent: 24.0,
            song_text_pad: 16.0,
            song_thumbnail_aspect: 1.6,
            song_thumbnail_wide_aspect: 7.0,
            song_thumbnail_inset: 3.0,
            song_thumbnail_fade_ms: 200.0,
            song_plate_fade_ms: 400.0,
            song_plate_dim_left: 0.5,
            song_plate_dim_right: 0.8,
            song_expand_ms: 250.0,
            song_title_size: typography::LG,
            song_detail_size: typography::MD,
            song_info_title_size: typography::XL,
            song_info_artist_size: typography::BASE,
            song_info_detail_size: typography::SM,
            song_search_height: 44.0,
            song_filter_height: 32.0,
            song_filter_gap: 6.0,
            song_filter_shares: [0.21, 0.21, 0.22],
            song_filter_handle: 6.0,
            song_filter_label_width: 27.0,
            song_filter_size: typography::MD,
            song_header_height: 36.0,
            song_status_size: typography::LG,
            song_bar_height: 6.0,
            song_bar_track_fill: Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.16,
            },
            song_score_row_height: 40.0,
            song_score_size: typography::XL,
            song_score_caption_size: typography::SM,
            song_score_value_size: typography::MD,
            song_score_enter_delay_ms: 200.0,
            song_score_enter_stagger_ms: 30.0,
            song_score_enter_ms: 300.0,
            song_score_rank_width: 40.0,
            song_board_ms: 300.0,
            song_score_enter_offset: 20.0,
            mod_tile_width: 290.0,
            mod_tile_height: 56.0,
            mod_tile_pitch: 62.0,
            mod_column_gap: 10.0,
            // Harder, scores more: red; easier: green, as lazer's.
            mod_multiplier_up: error,
            mod_multiplier_down: success,
            mod_settings_dim: Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.4,
            },
            mod_backdrop_fill: Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.55,
            },
            mod_column_fill: alpha(p.panel(), 0.94),
            mod_column_header_height: 42.0,
            mod_column_pad: 7.0,
            mod_panel_top: 0.12,
            song_info_transition_ms: 400.0,
            song_info_text_fade_ms: 250.0,
            menu_hover_ms: 500.0,
            menu_expand_ms: 500.0,
            menu_expand_delay_ms: 150.0,
            menu_bar_fade_ms: 300.0,
            menu_logo_open_ms: 300.0,
            menu_logo_close_ms: 800.0,
            menu_stable_open_ms: 350.0,
            menu_stable_close_ms: 500.0,
            menu_stable_hover_ms: 200.0,
            logo_hover_ms: 500.0,
            logo_press_ms: 1000.0,
            logo_release_ms: 500.0,
            logo_click_flash_ms: 1500.0,
            logo_side_fade_in_ms: 65.0,
            logo_particle_ms: 1400.0,
            results_overscroll_out_ms: 100.0,
            results_overscroll_back_ms: 500.0,
            results_hover_ms: 100.0,
            results_scroll_ms: 200.0,
            song_footer_away_ms: 250.0,
            toast_width: typography::units(372.0 * typography::NOTICE_SCALE),
            toast_height: typography::units(56.0 * typography::NOTICE_SCALE),
            toast_pad: typography::units(14.0 * typography::NOTICE_SCALE),
            toast_transition_distance: 34.0 * 768.0 / 1080.0,
            toast_strip: typography::units(3.0 * typography::NOTICE_SCALE),
            toast_in_ms: 280.0,
            toast_out_ms: 220.0,
            toast_return_ms: 180.0,
            toast_show_ms: 5000.0,
            toast_action_width: typography::units(110.0 * typography::NOTICE_SCALE),
            toast_action_height: typography::units(30.0 * typography::NOTICE_SCALE),
            toast_action_gap: typography::units(12.0 * typography::NOTICE_SCALE),
            toast_icon: typography::units(20.0 * typography::NOTICE_SCALE),
            toast_action_fill: alpha(p.bg[3], 1.0),
            toast_action_hover_fill: alpha(lighter(p.bg[3], 0.12), 1.0),
            mod_tile_active_darken: 1.2,
            mod_panel_in_ms: 400.0,
            mod_panel_out_ms: 200.0,
            mod_column_stagger_ms: 30.0,
            mod_wave_ms: 320.0,
            mod_wave_stagger_ms: 40.0,
            mod_panel_distance: 700.0,
            results_margin: 24.0,
            results_title_size: typography::XXXL,
            results_rank_size: typography::display::RANK,
            results_text_size: typography::BASE,
            results_row_height: 34.0,
            results_panel_width: 400.0,
            results_column_gap: 48.0,
            results_header_weight: typography::BODY,
            rank_silver: Color::rgb(0.78, 0.82, 0.88),
            results_card_delay_ms: 120.0,
            results_card_ms: 420.0,
            results_card_stagger_ms: 60.0,
            results_fill_delay_ms: 440.0,
            results_fill_ms: 900.0,
            results_rank_ms: 330.0,
            results_landing_ms: crate::results::rank_drop::LANDING_MS,
            results_window_ms: 220.0,
            results_detail_ms: 320.0,
            widget_height: 40.0,
            widget_text_size: typography::LG,
            value_text_size: typography::MD,
            section_text_size: typography::XL,
            group_tracking: typography::GROUP_TRACKING,
            caption_size: typography::BASE,
            note_size: typography::SM,
            caption_weight: typography::BODY,
            caption_width: 100,
            widget_pad: 12.0,
            widget_toggle_width: 52.0,
            widget_toggle_height: 28.0,
            widget_knob_pad: 3.0,
            widget_track_height: 6.0,
            widget_knob_width: 12.0,
            widget_knob_height: 12.0,
            widget_value_width: 96.0,
            widget_value_gap: 16.0,
            widget_accent_fill: alpha(p.primary, 0.85),
            widget_popup_fill: alpha(p.raised(), 0.97),
            control_slide_ms: 180.0,
            toggle_ms: 150.0,
            toggle_stretch: 0.35,
            row_fade_ms: 120.0,
            changed_dot_ms: 150.0,
            status_change_ms: 320.0,
            busy_turn_ms: 850.0,
            settings_badge_ms: 220.0,
            settings_badge_from: 0.6,
            settings_badge_bump: 0.25,
            notification_badge_pulse_ms: 1600.0,
            notification_badge_pulse_depth: 0.32,
            notice_detail: hex(0xa79db3),
            notice_faint: hex(0x756b82),
            notice_toast_shadow: Shadow::px(28.0, 10.0, 0.5),
            notice_card_shadow: Shadow::px(14.0, 4.0, 0.35),
            notice_panel_shadow: Shadow::px(60.0, 0.0, 0.5),
            notification_switch_ms: 220.0,
            practice_bar_ms: 220.0,
            slider_grab_ms: 120.0,
            slider_chip_delay_ms: 80.0,
            slider_chip_ms: 250.0,
            slider_chip_pop: 0.12,
            restart_flash_ms: 450.0,
            settings_wave_ms: 330.0,
            settings_wave_stagger_ms: 60.0,
            settings_wave_rise: 28.0,
            settings_results_ms: 130.0,
            settings_results_rise: 10.0,
            settings_page_ms: 250.0,
            hold_confirm_ms: 1000.0,
            hold_cancel_ms: 150.0,
            control_press_scale: 0.96,
            focus_ring_width: 2.0,
            focus_ring_gap: 2.0,
            changed_dot_size: 6.0,
            link_tile_height: 72.0,
            link_tile_icon: 28.0,
            segmented_inset: 3.0,
            tooltip_delay_ms: 400.0,
            tooltip_fade_ms: 120.0,
            ui_scale_ms: 500.0,
            tooltip_max_width: 280.0,
            tooltip_mark_size: 18.0,
            tooltip_gap: 6.0,
            badge_text_size: typography::XS,
            badge_pad: 6.0,
            badge_plate_alpha: 0.18,
            text_field_error_gap: 4.0,
            settings_margin: 32.0,
            settings_title_size: typography::XXL,
            settings_tab_size: 48.0,
            settings_tab_gap: 8.0,
            settings_row_pitch: 52.0,
            settings_label_ratio: 0.45,
            settings_marker_size: 14.0,
            settings_cell: 8.0,
            settings_strip_width: 73.0,
            settings_side: 20.0,
            settings_card_pad: 12.0,
            settings_subtitle_size: typography::BASE,
            settings_search_size: typography::BASE,
            settings_section_icon: 32.0,
            // 50 px at 1080p in the settings panel; its fields are 46.
            settings_button_height: 43.3,
            settings_panel_width: 560.0,
            settings_screen_shift: 0.05,
            settings_panel_fill: alpha(p.background(), 0.9),
            settings_dim_fill: Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.5,
            },
            settings_panel_ms: 420.0,
            settings_trail: 44.0,
            settings_trail_stagger_ms: 28.0,
            exit_fade_ms: 250.0,
            footer_slide_ms: 400.0,
            footer_hover_ms: 150.0,
            footer_press_ms: 60.0,
            footer_release_ms: 260.0,
            footer_flash_ms: 450.0,
            mods_plate_ms: 240.0,
            footer_pop: 0.04,
            footer_flash_mix: 0.55,
            toolbar_height: 40.0,
            toolbar_icon_share: 0.5,
            toolbar_chip_width: 1.0,
            toolbar_popup_width: 1.0,
            toolbar_popup_height: 1.0,
            toolbar_floating_margins: [12.0, 12.0, 0.0, 12.0],
            toolbar_gap: 2.0,
            toolbar_fill: p.panel(),
            toolbar_style: crate::toolbar::ToolbarStyle::Solid,
            toolbar_fade_length: crate::toolbar::DEFAULT_FADE_LENGTH,
            toolbar_visibility: crate::toolbar::ToolbarVisibility::Always,
            results_toolbar: true,
            pinned_style: crate::toolbar::PinnedStyle::default(),
            // The settings default to the pill; the base theme keeps the plain button.
            toolbar_player: crate::toolbar::ToolbarPlayer::Button,
            toolbar_player_scale: 1.0,
            toolbar_blur_radius: 24.0,
            toolbar_clock_size: typography::LG,
            toolbar_popup_open_ms: 280.0,
            toolbar_popup_close_ms: 180.0,
            toolbar_popup_scale_from: 0.96,
            toolbar_popup_slide: 8.0,
            toolbar_slide_ms: 500.0,
            // The mockups' card is 420 x 188 px at 1080p, a pill's popup 480 px wide.
            player_width: 299.0,
            player_height: 134.0,
            player_pad: 11.4,
            player_header: 65.0,
            player_pill_width: 341.0,
            player_pill_height: 112.0,
            player_main_button: 1.25,
            player_disc_turn_ms: 8000.0,
            player_title_size: typography::XL,
            player_artist_size: typography::BASE,
            player_bar_height: 4.0,
            player_button: 24.0,
            player_cover_dim: 0.35,
            player_hover_ms: 120.0,
            player_press_ms: 80.0,
            player_press_scale: 0.94,
            player_bar_hot: 1.8,
            player_bar_ms: 150.0,
            player_fill_ms: 220.0,
            player_swap_ms: 250.0,
            player_cover_ms: 250.0,
            player_button_shadow: 0.4,
            player_glow_width: 16.0,
            player_glow_rest: 0.35,
            player_glow_breath: 0.25,
            player_outline_width: 2.0,
            player_resize_ms: 250.0,
            player_queue_ms: 280.0,
            player_queue_stagger_ms: 15.0,
            player_part_ms: 150.0,
            player_remove_ms: 180.0,
            loader_push_delay_ms: 1800.0,
            loader_fade_ms: 500.0,
            loader_grow_ms: 650.0,
            loader_card_from: 0.7,
            // The column comes in with the card (`storyboard-play.png`, 450 ms).
            loader_column_ms: 450.0,
            loader_out_ms: 300.0,
            // `loader.png` at 1080 lines: 30 px in; the column and its rows are larger than
            // the mockup's, as the user asked, to match the rest of the interface.
            loader_column_width: 290.0,
            loader_margin: 19.0,
            loader_group_gap: 9.0,
            loader_header: 32.0,
            loader_title_size: 31.0,
            loader_artist_size: 15.5,
            loader_slider_row: 46.0,
            loader_toggle_row: 30.0,
            loader_logo_size: 97.0,
            loader_logo_rise: 187.0,
            loader_bar_width: 142.0,
            loader_bar_row: 17.0,
            loader_direct_logo: 48.0,
            loader_arc_turn_ms: 900.0,
            loader_arc_fade_ms: 200.0,
            loader_blur: 28.0,
            intro_backdrop: Color::rgb(0.0, 0.0, 0.0),
            scheme,
            accent: p.primary,
            bg: p.bg,
            primary: p.primary,
            primary_light: p.primary_light,
            control_accent: p.control_accent,
            highlight: p.highlight,
            success,
            warning,
            error,
            info,
            animations: Animations::Full,
            hotkey_hints: true,
            animation_speed: 1.0,
            ui_scale,
            button_radius: 8.0,
            panel_radius: 14.0,
            outline_width: 2.0,
            effects: true,
            effect_speed: 0.3,
            glow_width: 14.0,
            glow_alpha: 0.55,
            glow_pulse: 0.35,
            pattern_card: 0.35,
            button_tint_alpha: 0.25,
            pattern_alpha: 0.25,
            selection_alpha: 0.5,
            menu_button_tints: [
                p.primary,
                Color::rgb(0.40, 0.80, 1.0),
                Color::rgb(0.93, 0.27, 0.40),
            ],
            // lazer: Lime1, Red1, Blue1, Purple1, Pink1.
            mod_column_tints: [
                Color::rgb(0.70, 1.0, 0.40),
                Color::rgb(1.0, 0.40, 0.40),
                Color::rgb(0.40, 0.80, 1.0),
                Color::rgb(0.55, 0.40, 1.0),
                Color::rgb(1.0, 0.40, 0.67),
                // System: lazer's grey.
                Color::rgb(0.55, 0.55, 0.55),
            ],
            difficulty_glow_scale: 1.0,
            star_pill_pad: 7.0,
            star_icon_size: 10.0,
            star_icon_gap: 3.0,
            // Lazer's 700 at its UI scale 0.85 on a 1080p window, in reference units.
            song_info_width: 420.0,
            song_info_widescreen_bonus: 100.0 / 700.0,
            song_info_width_mult: 1.0,
            song_info_height_mult: 1.0,
            song_info_auto_width: false,
            wedge_radius: 10.0,
            wedge_fade: 0.67,
            difficulty_dot_size: 7.0,
            difficulty_dot_gap: 4.0,
            background_motion: 0.06,
            background_motion_seconds: 40.0,
            parallax_background: 0.02,
            parallax_menu: 0.01,
            parallax_half_life: 0.04,
            background_blur: 12.0,
            menu_background_dim: 0.5,
            logo: scheme.logo(p.primary),
            menu_lazer_tints: scheme.menu_tints(&p),
            menu_bar_fill: alpha(p.bg[0], 0.82),
            menu_lazer_icon_size: 30.0,
            menu_lazer_label_size: typography::BASE,
            menu_particle_colours: [Color::rgb(1.0, 0.62, 0.94), Color::rgb(0.72, 0.96, 0.88)],
            menu_side_flash: alpha(p.primary, 0.6),
            menu_panel_fill: alpha(p.panel(), 0.62),
            menu_panel_pad: 28.0,
            cursor_size: 30.0,
            // Dark with a light rim (ADR-0167).
            cursor_fill: Color::rgb(0.11, 0.12, 0.16),
            cursor_outline_colour: Color {
                r: 0.94,
                g: 0.95,
                b: 1.0,
                a: 0.92,
            },
            cursor_outline: 0.075,
            cursor_tilt_degrees: 24.3,
            cursor_press_scale: 0.9,
            cursor_press_in_ms: 800.0,
            cursor_press_out_ms: 500.0,
            cursor_glow_in_ms: 800.0,
            cursor_glow_out_ms: 500.0,
            cursor_rotate_ms: 120.0,
            cursor_rotate_back_ms: 400.0,
            cursor_drag_start: 80.0,
            cursor_drag_float: 60.0,
            cursor_gameplay_size: 28.0,
            cursor_ring: 1.0 / 6.0,
            cursor_inner_ring: 1.0 / 3.0,
            cursor_ring_fill_alpha: 0.55,
            cursor_inner_ring_alpha: 0.5,
            cursor_dot: 0.14,
            cursor_gameplay_glow: 5.0,
            shadow: 1.0,
            shadow_alpha: 0.45,
            shadow_radius: 10.0,
            shadow_offset: 3.0,
            text_shadow_alpha: 0.5,
            text_shadow_offset: 1.5,
            cursor_fx: CursorFx::default(),
            cursor_spin_delay_ms: 1500.0,
            cursor_spin_period_ms: 2600.0,
            cursor_spin_back_ms: 450.0,
            cursor_trail_spacing: 6.0,
            cursor_trail_ms: 140.0,
            cursor_trail_alpha: 0.35,
            cursor_ripple_ms: 450.0,
            cursor_ripple_size: 1.4,
            cursor_ripple_alpha: 0.6,
            volume_ring_master: 110.0,
            volume_ring: 84.0,
            volume_card_pad: 10.0,
            volume_gap: 10.0,
            volume_margin: 12.0,
            volume_label_size: typography::SM,
            volume_value_size: typography::display::VOLUME,
            volume_stroke: 0.11,
            volume_column: 0.26,
            volume_bar: 0.14,
            volume_track_alpha: 0.2,
            volume_backdrop: Color {
                a: 0.75,
                ..Color::rgb(0.0, 0.0, 0.0)
            },
            volume_backdrop_depth: 300.0,
            volume_in_ms: 250.0,
            volume_out_ms: 200.0,
            volume_value_ms: 400.0,
            volume_select_ms: 200.0,
            volume_select_scale: 1.04,
            // One distinct colour for each of the four meters (ADR-0210).
            volume_tints: [
                hex(0xffc65c),
                Color::rgb(0.35, 0.72, 0.95),
                p.primary,
                hex(0xff6fb8),
            ],
            volume_muted_tint: lighter(p.bg[4], 0.30),
            volume_spark_ms: 650.0,
            volume_spark_speed: 150.0,
            volume_spark_size: 4.0,
            volume_sparks: 12,
            loader_fold_ms: 250.0,
            loader_fold_stagger: 0.1,
            loader_card_idle: Color {
                a: 0.45,
                ..Color::rgb(0.0, 0.0, 0.0)
            },
            loader_card_fade_ms: 300.0,
            loader_held_fade_ms: 200.0,
            loader_resume_ms: 500.0,
            loader_offset_gap: 4.0,
            loader_offset_button: 26.0,
            loader_offset_line: 17.0,
            loader_scroll_step: 48.0,
            loader_stable: StableLoader::MEASURED,
            // Measured on stable: the bar lets about half of the scene through.
            loader_stable_fill: Color {
                a: 0.47,
                ..Color::rgb(0.0, 0.0, 0.0)
            },
            loader_stable_in_ms: 400.0,
            loader_stable_out_ms: 600.0,
            loader_stable_hold_ms: 500.0,
            loader_stable_move: 30.0,
            loader_stable_spinner: 40.0,
            loader_stable_spinner_turn_ms: 1500.0,
            loader_stable_spinner_delay_ms: 1000.0,
            loader_stable_spinner_fade_ms: 400.0,
            ui_stable: false,
            settings_stable: StableSettings::MEASURED.in_palette(&p, error),
            skin_osd_in_ms: 300.0,
            skin_osd_hold_ms: 1500.0,
            skin_osd_out_ms: 700.0,
            skin_osd_slide_ms: 250.0,
            skin_osd_rise: typography::units(14.0),
            skin_osd_width: typography::units(500.0),
            skin_osd_height: typography::units(58.0),
            skin_osd_radius: typography::units(29.0),
            skin_osd_alpha: 0.7,
            skin_osd_name_size: typography::units(21.0),
            skin_osd_side_size: typography::units(16.0),
            menu_links_period_ms: 8000.0,
            menu_links_slide_ms: 500.0,
            menu_links_hover_ms: 220.0,
            menu_links_drift_ms: 14_000.0,
            menu_links_lift: typography::units(5.0),
            key_hints_fade_ms: 200.0,
            mod_effect_ms: 420.0,
            mod_effect_pulse_ms: 420.0,
            mod_settings_ms: 240.0,
            mod_page_ms: 220.0,
            mod_scroll_ms: 50.0,
            mod_tip_ms: 200.0,
            mod_tip_rise: 8.0,
            mod_wave_rise: 40.0,
        }
    }

    /// The same theme with the effects on or off (ADR-0123).
    pub fn with_effects(self, effects: bool) -> Theme {
        Theme { effects, ..self }
    }

    /// The same theme with the shadows at `strength` (ADR-0136), held to `[0, 2]`; not a
    /// number means none.
    pub fn with_shadow(self, strength: f32) -> Theme {
        let shadow = if strength.is_finite() {
            strength.clamp(0.0, 2.0)
        } else {
            0.0
        };
        Theme { shadow, ..self }
    }

    /// The same theme with SLAM's menu cursor showing `fx` (ADR-0136).
    pub fn with_cursor_fx(self, cursor_fx: CursorFx) -> Theme {
        Theme { cursor_fx, ..self }
    }

    /// The same theme with the keys' hints shown or hidden.
    pub fn with_hotkey_hints(self, hotkey_hints: bool) -> Theme {
        Theme {
            hotkey_hints,
            ..self
        }
    }

    /// The same theme with the animations in `mode` at `speed` (ADR-0210; held to
    /// [`ANIMATION_SPEED_RANGE`], not a number means 1): the interface's durations are
    /// divided by the speed, `Off` makes them [`INSTANT_MS`], `Reduced` and `Off` drop the
    /// slides, pops and parallax. The caret's blink, a toast's stay, the loader's wait and
    /// the menu cursor (its own settings) keep their times. Applied once, to a theme from
    /// [`Theme::new`].
    pub fn with_animations(self, mode: Animations, speed: f32) -> Theme {
        let speed = if speed.is_finite() {
            speed.clamp(ANIMATION_SPEED_RANGE.0, ANIMATION_SPEED_RANGE.1)
        } else {
            1.0
        };
        let mut t = Theme {
            animations: mode,
            animation_speed: speed,
            ..self
        };
        let length = |ms: f32| match mode {
            Animations::Off => INSTANT_MS,
            Animations::Full | Animations::Reduced => ms / speed,
        };
        // The marker only fades, so reduced animations keep it.
        t.song_mock.marker_ms = if mode != Animations::Off {
            t.song_mock.marker_ms / speed
        } else {
            INSTANT_MS
        };
        macro_rules! scale {
            ($($field:ident),* $(,)?) => { $( t.$field = length(t.$field); )* };
        }
        scale!(
            type_in_ms,
            erase_pop_ms,
            caret_fade_ms,
            scrollbar_fade_ms,
            song_scrollbar_ease_ms,
            settings_tab_fade_ms,
            star_colour_ease_ms,
            song_row_ease_ms,
            song_shift_ms,
            song_thumbnail_fade_ms,
            song_plate_fade_ms,
            song_expand_ms,
            song_score_enter_delay_ms,
            song_score_enter_stagger_ms,
            song_score_enter_ms,
            song_board_ms,
            toast_in_ms,
            toast_out_ms,
            toast_return_ms,
            song_info_transition_ms,
            song_info_text_fade_ms,
            mod_panel_in_ms,
            mod_panel_out_ms,
            mod_column_stagger_ms,
            settings_panel_ms,
            settings_trail_stagger_ms,
            exit_fade_ms,
            footer_slide_ms,
            footer_hover_ms,
            footer_press_ms,
            footer_release_ms,
            footer_flash_ms,
            mods_plate_ms,
            toolbar_popup_open_ms,
            toolbar_popup_close_ms,
            toolbar_slide_ms,
            player_resize_ms,
            player_hover_ms,
            player_press_ms,
            player_bar_ms,
            player_fill_ms,
            player_swap_ms,
            player_cover_ms,
            player_queue_ms,
            player_queue_stagger_ms,
            player_part_ms,
            player_remove_ms,
            results_card_delay_ms,
            results_card_ms,
            results_card_stagger_ms,
            results_fill_delay_ms,
            results_fill_ms,
            results_rank_ms,
            results_landing_ms,
            results_window_ms,
            results_detail_ms,
            loader_fade_ms,
            loader_grow_ms,
            loader_column_ms,
            loader_out_ms,
            loader_arc_fade_ms,
            loader_fold_ms,
            loader_card_fade_ms,
            loader_held_fade_ms,
            loader_stable_in_ms,
            loader_stable_out_ms,
            loader_stable_spinner_fade_ms,
            skin_osd_in_ms,
            skin_osd_out_ms,
            skin_osd_slide_ms,
            menu_links_slide_ms,
            menu_links_hover_ms,
            key_hints_fade_ms,
            volume_in_ms,
            volume_out_ms,
            volume_value_ms,
            volume_select_ms,
            volume_spark_ms,
            menu_hover_ms,
            menu_expand_ms,
            menu_expand_delay_ms,
            menu_bar_fade_ms,
            menu_logo_open_ms,
            menu_logo_close_ms,
            menu_stable_open_ms,
            menu_stable_close_ms,
            menu_stable_hover_ms,
            logo_hover_ms,
            logo_press_ms,
            logo_release_ms,
            logo_click_flash_ms,
            logo_side_fade_in_ms,
            logo_particle_ms,
            results_overscroll_out_ms,
            results_overscroll_back_ms,
            results_hover_ms,
            results_scroll_ms,
            song_footer_away_ms,
            control_slide_ms,
            toggle_ms,
            row_fade_ms,
            changed_dot_ms,
            status_change_ms,
            busy_turn_ms,
            settings_badge_ms,
            notification_badge_pulse_ms,
            notification_switch_ms,
            practice_bar_ms,
            slider_grab_ms,
            slider_chip_delay_ms,
            slider_chip_ms,
            restart_flash_ms,
            settings_wave_ms,
            settings_wave_stagger_ms,
            mod_wave_ms,
            mod_wave_stagger_ms,
            settings_results_ms,
            settings_page_ms,
            hold_cancel_ms,
            tooltip_fade_ms,
            ui_scale_ms,
            mod_effect_ms,
            mod_effect_pulse_ms,
            mod_settings_ms,
            mod_page_ms,
            mod_scroll_ms,
            mod_tip_ms,
        );
        if mode != Animations::Full {
            t.type_slide = 0.0;
            t.erase_pop = 0.0;
            t.song_score_enter_offset = 0.0;
            t.mod_panel_distance = 0.0;
            t.footer_pop = 0.0;
            t.toolbar_popup_slide = 0.0;
            t.toolbar_popup_scale_from = 1.0;
            t.player_press_scale = 1.0;
            t.control_press_scale = 1.0;
            t.toggle_stretch = 0.0;
            t.slider_chip_pop = 0.0;
            t.settings_badge_from = 1.0;
            t.settings_badge_bump = 0.0;
            t.settings_wave_rise = 0.0;
            t.mod_wave_rise = 0.0;
            t.mod_tip_rise = 0.0;
            t.settings_trail = 0.0;
            t.settings_results_rise = 0.0;
            t.loader_card_from = 1.0;
            t.volume_select_scale = 1.0;
            t.volume_sparks = 0;
            t.background_motion = 0.0;
            t.parallax_background = 0.0;
            t.parallax_menu = 0.0;
        }
        t
    }

    /// A token's milliseconds as whole nanoseconds, at least one: a divisor that is never
    /// zero, also with the animations off ([`INSTANT_MS`] is 1 microsecond).
    pub fn ns(ms: f32) -> u64 {
        (f64::from(ms) * 1e6).round().max(1.0) as u64
    }

    /// A screen transition's length in nanoseconds, `ns` at speed 1 (ADR-0210): divided by
    /// the speed, none with the animations off.
    pub fn transition_ns(&self, ns: u64) -> u64 {
        match self.animations {
            Animations::Off => 0,
            Animations::Full | Animations::Reduced => {
                (ns as f64 / f64::from(self.animation_speed)).round() as u64
            }
        }
    }

    /// The same theme at another interface scale: the in-game overlays take the game's.
    pub fn with_ui_scale(self, ui_scale: f32) -> Theme {
        Theme {
            ui_scale: Theme::new(self.scheme, ui_scale).ui_scale,
            ..self
        }
    }

    /// Whether `other` looks the same apart from the interface scale (ADR-0230): a scale
    /// step alone asks for no new views.
    pub fn same_style(&self, other: &Theme) -> bool {
        *self
            == Theme {
                ui_scale: self.ui_scale,
                ..*other
            }
    }

    /// Factor from reference sizes to pixels on a window `height` pixels high.
    pub fn scale(&self, height: f32) -> f32 {
        height / self.reference_height * self.ui_scale
    }

    /// Space above menu content in reference units, including the floating bar's margins.
    pub fn toolbar_extent(&self) -> f32 {
        if self.toolbar_visibility != crate::toolbar::ToolbarVisibility::Always {
            return 0.0;
        }
        let [top, _, bottom, _] = self.toolbar_margins();
        top + self.toolbar_height + bottom
    }

    pub(crate) fn toolbar_margins(&self) -> [f32; 4] {
        if self.toolbar_style == crate::toolbar::ToolbarStyle::Floating {
            self.toolbar_floating_margins
        } else {
            [0.0; 4]
        }
    }

    /// The pattern's strength on the selected beatmap card (ADR-0131, ADR-0210): 0 with the
    /// effects off, so the shader skips it.
    pub fn pattern(&self) -> f32 {
        if self.effects { self.pattern_card } else { 0.0 }
    }

    /// The shadow of light text or an icon of `colour` (ADR-0210): `None` when the shadows
    /// are off, the colour is dark (relative luminance of its sRGB-encoded channels under
    /// 0.5; dark text on light plates gets none) or nearly transparent. Otherwise a black
    /// colour as strong as the shadow setting and the text's own opacity, and its offset
    /// in pixels at `scale` pixels per reference unit.
    pub fn text_shadow(&self, colour: Color, scale: f32) -> Option<(Color, [f32; 2])> {
        let luminance = 0.2126 * colour.r + 0.7152 * colour.g + 0.0722 * colour.b;
        if self.shadow <= 0.0 || colour.a < TEXT_SHADOW_MIN_ALPHA || luminance < 0.5 {
            return None;
        }
        let alpha = (self.text_shadow_alpha * self.shadow * colour.a).min(0.95);
        Some((
            Color {
                a: alpha,
                ..Color::BLACK
            },
            [0.0, self.text_shadow_offset * scale],
        ))
    }
}

/// Text fainter than this has no shadow (see [`Theme::text_shadow`]).
const TEXT_SHADOW_MIN_ALPHA: f32 = 0.05;

/// `colour` with its alpha multiplied by `opacity`.
pub fn faded(colour: Color, opacity: f32) -> Color {
    Color {
        a: colour.a * opacity,
        ..colour
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_slider_knob_is_a_circle() {
        let theme = Theme::default();
        assert_eq!(theme.widget_knob_width, theme.widget_knob_height);
        assert!(theme.widget_knob_width > theme.widget_track_height);
    }

    #[test]
    fn caption_tokens_are_small_and_lighter() {
        let theme = Theme::new(ColourScheme::default(), 1.0);
        assert!(theme.caption_size < theme.widget_text_size);
        assert!(theme.note_size < theme.caption_size);
        assert!(theme.caption_weight <= theme.font_weight);
        assert!(theme.font_weight < theme.semibold_weight);
        assert_eq!(theme.semibold_weight, theme.heading_weight);
        let face = theme.caption_face(2.0);
        assert_eq!(face.size, theme.caption_size * 2.0);
        assert_eq!(theme.note_face(2.0).size, theme.note_size * 2.0);
        assert_eq!(face.weight, theme.caption_weight);
    }

    use super::*;

    #[test]
    fn scheme_names_round_trip() {
        for scheme in ColourScheme::ALL {
            assert_eq!(ColourScheme::from_name(scheme.name()), Some(scheme));
        }
        assert_eq!(ColourScheme::from_name("purple"), None);
    }

    #[test]
    fn the_default_is_slams_violet() {
        let theme = Theme::default();
        assert_eq!(theme.scheme, ColourScheme::Slam);
        assert_eq!(theme.primary, hex(0xa46cf5));
        assert_eq!(theme.primary_light, hex(0xd0b4fb));
        assert_eq!(theme.control_accent, hex(0xff6fb8));
        assert_eq!(theme.highlight, hex(0xff9a5c));
        assert_eq!(theme.accent, theme.primary);
        assert_eq!(theme.background, theme.bg[0]);
        // Hover lightens the fill instead of washing it in the accent (ADR-0136).
        assert!(theme.button_hover_fill.r < 0.3);
        assert!(theme.button_hover_fill.r > theme.button_fill.r);
    }

    #[test]
    fn pink_keeps_its_colours() {
        let theme = Theme::new(ColourScheme::Pink, 1.0);
        assert_eq!(theme.accent, Color::rgb(1.0, 0.4, 0.7));
        assert_eq!(theme.menu_button_tints[0], theme.accent);
    }

    #[test]
    fn every_scheme_has_lightening_background_steps_and_shared_meaning_colours() {
        let luma = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let slam = Theme::default();
        for scheme in ColourScheme::ALL {
            let theme = Theme::new(scheme, 1.0);
            for pair in theme.bg.windows(2) {
                assert!(luma(pair[0]) < luma(pair[1]), "{scheme:?}");
            }
            assert!(
                luma(theme.primary) < luma(theme.primary_light),
                "{scheme:?}"
            );
            // The texts read on every step (WCAG's 4.5 with its rough linear luminance).
            let linear = |c: Color| {
                luma(Color {
                    r: c.r.powf(2.2),
                    g: c.g.powf(2.2),
                    b: c.b.powf(2.2),
                    a: 1.0,
                })
            };
            let contrast = (linear(theme.text) + 0.05) / (linear(theme.bg[4]) + 0.05);
            assert!(contrast > 4.5, "{scheme:?} {contrast}");
            assert_eq!(ColourScheme::from_name(scheme.name()), Some(scheme));
            assert_eq!(
                [theme.success, theme.warning, theme.error, theme.info],
                [slam.success, slam.warning, slam.error, slam.info]
            );
        }
    }

    #[test]
    fn animation_names_round_trip() {
        for mode in Animations::ALL {
            assert_eq!(Animations::from_name(mode.name()), Some(mode));
        }
        assert_eq!(Animations::from_name("none"), None);
    }

    #[test]
    fn the_animation_speed_divides_the_durations() {
        let theme = Theme::default();
        let fast = theme.with_animations(Animations::Full, 2.0);
        assert_eq!(fast.settings_panel_ms, theme.settings_panel_ms / 2.0);
        assert_eq!(fast.toast_in_ms, theme.toast_in_ms / 2.0);
        assert_eq!(fast.transition_ns(400), 200);
        // Times that are not motion keep theirs.
        assert_eq!(fast.toast_show_ms, theme.toast_show_ms);
        assert_eq!(fast.caret_blink_ms, theme.caret_blink_ms);
        assert_eq!(fast.cursor_press_in_ms, theme.cursor_press_in_ms);
        assert_eq!(fast.toolbar_popup_slide, theme.toolbar_popup_slide);
        let slow = theme.with_animations(Animations::Full, 9.0);
        assert_eq!(slow.animation_speed, ANIMATION_SPEED_RANGE.1);
        let odd = theme.with_animations(Animations::Full, f32::NAN);
        assert_eq!(odd, theme);
    }

    #[test]
    fn reduced_animations_keep_the_fades_and_drop_the_motion() {
        let theme = Theme::default();
        let reduced = theme.with_animations(Animations::Reduced, 1.0);
        assert_eq!(reduced.settings_panel_ms, theme.settings_panel_ms);
        assert_eq!(reduced.toolbar_popup_slide, 0.0);
        assert_eq!(reduced.toolbar_popup_scale_from, 1.0);
        assert_eq!(reduced.parallax_background, 0.0);
        assert_eq!(reduced.background_motion, 0.0);
        assert_eq!(reduced.transition_ns(400), 400);
    }

    #[test]
    fn animations_off_are_instant_but_finite() {
        let off = Theme::default().with_animations(Animations::Off, 0.5);
        assert_eq!(off.settings_panel_ms, INSTANT_MS);
        assert_eq!(off.volume_in_ms, INSTANT_MS);
        assert!((0.0 / off.mod_panel_in_ms).is_finite());
        assert_eq!(off.transition_ns(400), 0);
        assert_eq!(off.mod_panel_distance, 0.0);
    }

    #[test]
    fn the_menu_logo_and_results_motion_follows_the_speed_and_the_mode() {
        let theme = Theme::default();
        let fast = theme.with_animations(Animations::Full, 2.0);
        assert_eq!(fast.menu_hover_ms, theme.menu_hover_ms / 2.0);
        assert_eq!(fast.logo_press_ms, theme.logo_press_ms / 2.0);
        assert_eq!(fast.results_scroll_ms, theme.results_scroll_ms / 2.0);
        assert_eq!(fast.song_footer_away_ms, theme.song_footer_away_ms / 2.0);
        let off = theme.with_animations(Animations::Off, 1.0);
        for ms in [
            off.menu_logo_open_ms,
            off.menu_stable_close_ms,
            off.logo_particle_ms,
            off.results_overscroll_back_ms,
            off.results_hover_ms,
        ] {
            assert_eq!(ms, INSTANT_MS);
            assert_eq!(Theme::ns(ms), 1_000);
        }
    }

    #[test]
    fn the_scale_alone_does_not_change_the_style() {
        let theme = Theme::default();
        assert!(theme.same_style(&theme.with_ui_scale(1.5)));
        assert!(!theme.same_style(&Theme::new(ColourScheme::Pink, 1.0).with_effects(false)));
        let off = theme.with_animations(Animations::Off, 1.0);
        assert!(!theme.same_style(&off));
        assert_eq!(off.ui_scale_ms, INSTANT_MS);
    }

    #[test]
    fn schemes_differ_in_their_accent() {
        let accents: Vec<_> = ColourScheme::ALL.map(|s| Theme::new(s, 1.0).accent).into();
        for (i, a) in accents.iter().enumerate() {
            assert!(accents[i + 1..].iter().all(|b| b != a));
        }
    }

    #[test]
    fn stables_settings_panel_takes_the_schemes_colours_and_keeps_its_sizes() {
        // Colour distance, 0 to 1 per channel.
        let far = |a: Color, b: Color| {
            (a.r - b.r)
                .abs()
                .max((a.g - b.g).abs())
                .max((a.b - b.b).abs())
        };
        let measured = StableSettings::MEASURED;
        let pink = Theme::new(ColourScheme::Pink, 1.0).settings_stable;
        // With the Pink scheme the panel reads as stable's: its pink, dark strip and veil,
        // grey group line, a yellow bar for changed rows.
        for (got, want) in [
            (pink.strip_fill, measured.strip_fill),
            (pink.group_line_colour, measured.group_line_colour),
            (pink.strip_colour, measured.strip_colour),
            (pink.ring_off, measured.ring_off),
        ] {
            assert!(far(got, want) < 0.12, "{got:?} {want:?}");
        }
        assert!(far(pink.accent, measured.accent) < 0.25);
        assert!(far(pink.changed, measured.changed) < 0.25);
        assert!((pink.veil.a - measured.veil.a).abs() < 1e-6);
        for scheme in ColourScheme::ALL {
            let theme = Theme::new(scheme, 1.0);
            let m = theme.settings_stable;
            // The sizes are stable's, the colours the scheme's.
            assert_eq!(m.panel, measured.panel);
            assert_eq!(m.row_pitch, measured.row_pitch);
            assert_eq!(m.accent, theme.primary);
            assert_eq!(m.tab_bar, theme.primary);
            assert_eq!(m.section, theme.primary_light);
            assert_eq!(m.changed, theme.control_accent);
            assert_eq!(m.group_line_colour, theme.bg[4]);
            assert_eq!(m.button_danger, theme.error);
        }
        let slam = Theme::new(ColourScheme::Slam, 1.0).settings_stable;
        assert_ne!(slam.accent, pink.accent);
        assert_ne!(slam.strip_fill, pink.strip_fill);
    }

    #[test]
    fn the_interface_scale_multiplies_the_scale_within_its_range() {
        assert_eq!(Theme::new(ColourScheme::Pink, 1.25).scale(768.0), 1.25);
        assert_eq!(
            Theme::new(ColourScheme::Pink, 9.0).ui_scale,
            UI_SCALE_RANGE.1
        );
        assert_eq!(Theme::new(ColourScheme::Pink, f32::NAN).ui_scale, 1.0);
        let game = Theme::default().with_ui_scale(0.8);
        assert_eq!(game.scale(768.0), 0.8);
        assert_eq!(game.scheme, ColourScheme::Slam);
    }

    #[test]
    fn light_text_gets_a_shadow_and_dark_text_none() {
        let theme = Theme::default();
        let (colour, offset) = theme.text_shadow(Color::WHITE, 2.0).unwrap();
        assert_eq!((colour.r, colour.g, colour.b), (0.0, 0.0, 0.0));
        assert!((colour.a - theme.text_shadow_alpha * theme.shadow).abs() < 1e-6);
        assert_eq!(offset, [0.0, theme.text_shadow_offset * 2.0]);
        let (faint, _) = theme.text_shadow(faded(Color::WHITE, 0.5), 1.0).unwrap();
        assert!((faint.a - colour.a * 0.5).abs() < 1e-6);
        assert!(theme.text_shadow(Color::BLACK, 1.0).is_none());
        assert!(theme.text_shadow(theme.bg[0], 1.0).is_none());
        assert!(theme.text_shadow(faded(Color::WHITE, 0.01), 1.0).is_none());
        let mut flat = theme;
        flat.shadow = 0.0;
        assert!(flat.text_shadow(Color::WHITE, 1.0).is_none());
    }

    #[test]
    fn hotkey_hints_are_on_by_default_and_can_be_turned_off() {
        let theme = Theme::default();
        assert!(theme.hotkey_hints);
        let off = theme.with_hotkey_hints(false);
        assert!(!off.hotkey_hints);
        assert!(off.with_hotkey_hints(true).hotkey_hints);
        // Nothing else changes with it.
        assert_eq!(off.with_hotkey_hints(true), theme);
    }

    #[test]
    fn the_card_pattern_follows_the_effects() {
        let mut theme = Theme::default();
        assert_eq!(theme.pattern(), theme.pattern_card);
        theme.effects = false;
        assert_eq!(theme.pattern(), 0.0);
    }
}
