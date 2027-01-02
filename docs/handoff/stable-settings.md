# Stable look: the settings panel, as measured on stable

Measured on the user's recording of osu!stable at 1920x1080 (2027-01-02, first recording,
options opened from the main menu, Russian interface, default skin). Pixels at 1080 lines, from
the window's left and top. This is a measurement of stable itself, which ADR-0250 allows; g0v0's
settings template refers to stable's own code and is read only for how it behaves, never copied
(ADR-0320, group 2).

## Chrome

- **Strip of section icons:** 0..90 wide, colour `#080808`, opaque. Icons white, about 32 px,
  centred at x 43; first at y 177, then every 90 px (general, graphics, gameplay, audio, skin,
  input, editor, online, maintenance). The open section has a pink bar `#e2708b` at x 82..90
  over its icon's height (y 136..223 for the first). Hovered long enough (g0v0: 300 ms), the strip
  widens over the panel to about 320 px and shows the sections' names beside the icons.
- **Panel:** from the strip to x 705, a dark veil over the scene (the scene shows through at
  about 0.7 black). No cards: the rows stand straight on the veil.
- **Header (scrolls away):** «Опции» white, centred on the panel at x 397, cap top 100, cap height
  32 (about 44 px text). Under it, the subtitle «Настройка поведения osu!» in pink `#e16f8a`,
  about 24 px, y 140..165.
- **Search (stays pinned at the top when scrolled):** a magnifier and «введите название» white,
  about 30 px, centred, y 240..262.
- **Section title:** the section's name in caps, light blue `#39daf8`, about 48 px, right-aligned
  to x 672, y 328..366, with about 60 px above the first group.
- **Back button:** bottom left, pink `#e73399`, 0..130 wide, y 998..1065, a white circled
  chevron and «назад».

## Groups and rows

- **Group header:** bold caps, white, about 22 px, x 140, with wide letter spacing (y 412..430 for
  «ВХОД»). A grey line `#343434`, 2 px, at x 125..127 runs down the left of the whole group, from
  the header to its last row.
- **Row text:** white, about 22 px, starting at x 140; rows about 52 px apart.
- **Changed from default:** a yellow bar (about 10 px wide, x 124..134) left of the row, over the
  group line.
- **Checkbox:** a ring about 16 px across, 2 px, centred at x 153; label at x 175. Checked: a
  filled pink dot `#e6788f`. Unchecked: the ring in light grey.
- **Slider:** inline: the label with a colon, then a thin pink line (2 px) from after the label
  to x 688, with a hollow pink ring about 22 px across; the line stops at the ring.
- **Dropdown:** the label with a colon, then the value, on a darker strip (`#281420` over the veil)
  from x 139 to 686, about 32 px tall (y 612..642), a white chevron at the right (x 654..676).
- **Buttons:** full width x 140..680, about 38 px tall, white centred text; colours by kind:
  green `#73a019` (e.g. «Try out the new osu!(lazer) client!»), teal `#0f80a6` (most), pink for
  dangerous ones.
- **Tooltips:** a dark box with a thin light border and small text, beside the pointer.

## Frames

Full frames are in the project files, `slam-mockups/stable-look/ref/` (contact sheets of all four
recordings); extract more with
`ffmpeg -ss <s> -i <recording> -frames:v 1 frame.png`.
