//! The frame and update rates: a list of rates each, with a number field under it while the
//! rate is the player's own (ADR-0321).

use slam_ui::widgets::{LIVE_VALUES, MAX_NOTED, NoteValue, OptionNote, OptionNotes};

use super::*;
use crate::settings::model::REFRESH_MULTIPLES;
use crate::settings::{MIN_FRAME_HZ, MIN_UPDATE_HZ};

/// The number at the right of a list's item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Number {
    /// What the rate comes to on the display shown.
    Display,
    /// No limit: the infinity sign.
    Infinity,
    /// None: the name already says it.
    InName,
}

/// One item of a list of frame rates. Its name is the Fluent message `name`, given
/// `$times` of a multiple and `$value` of a fixed rate.
struct DrawItem {
    rate: DrawRate,
    name: &'static str,
    note: &'static str,
    number: Number,
}

const fn draw_item(
    rate: DrawRate,
    name: &'static str,
    note: &'static str,
    number: Number,
) -> DrawItem {
    DrawItem {
        rate,
        name,
        note,
        number,
    }
}

/// The frame rates of the gameplay and menu lists, in the order shown; "Custom" follows them.
#[rustfmt::skip]
const DRAW_ITEMS: &[DrawItem] = &[
    draw_item(DrawRate::Refresh(REFRESH_MULTIPLES[0]), "settings-frame-rate-times", "settings-frame-rate-note-2x", Number::Display),
    draw_item(DrawRate::Refresh(REFRESH_MULTIPLES[1]), "settings-frame-rate-times", "settings-frame-rate-note-4x", Number::Display),
    draw_item(DrawRate::Refresh(REFRESH_MULTIPLES[2]), "settings-frame-rate-times", "settings-frame-rate-note-8x", Number::Display),
    draw_item(DrawRate::Hz(1000.0), "settings-frame-rate-fps", "settings-frame-rate-note-1000", Number::InName),
    draw_item(DrawRate::Unlimited, "settings-option-unlimited", "settings-frame-rate-note-unlimited", Number::Infinity),
    draw_item(DrawRate::Vrr, "settings-frame-rate-vrr", "settings-frame-rate-note-vrr", Number::Display),
];

/// The update rates of the list with their notes; "Custom" follows them.
const UPDATE_ITEMS: &[(f64, &str)] = &[
    (1000.0, "settings-frame-update-note-1000"),
    (2000.0, "settings-frame-update-note-2000"),
    (4000.0, "settings-frame-update-note-4000"),
    (8000.0, "settings-frame-update-note-8000"),
];

// A list with "Custom" fits a dropdown with notes.
const _: () = assert!(DRAW_ITEMS.len() < MAX_NOTED && UPDATE_ITEMS.len() < MAX_NOTED);

/// One of the three rates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RateList {
    Draw,
    MenuDraw,
    Update,
}

impl RateList {
    /// The rate whose list `row` is.
    pub(super) fn of_list(row: Row) -> Option<RateList> {
        match row {
            Row::DrawRate => Some(RateList::Draw),
            Row::MenuDrawRate => Some(RateList::MenuDraw),
            Row::UpdateRate => Some(RateList::Update),
            _ => None,
        }
    }

    /// The rate whose number field `row` is.
    pub(super) fn of_field(row: Row) -> Option<RateList> {
        match row {
            Row::DrawHz => Some(RateList::Draw),
            Row::MenuDrawHz => Some(RateList::MenuDraw),
            Row::UpdateHz => Some(RateList::Update),
            _ => None,
        }
    }

    /// The list row of this rate.
    pub(super) fn list_row(self) -> Row {
        match self {
            RateList::Draw => Row::DrawRate,
            RateList::MenuDraw => Row::MenuDrawRate,
            RateList::Update => Row::UpdateRate,
        }
    }

    /// The index of "Custom", the last item.
    pub(super) fn custom(self) -> usize {
        match self {
            RateList::Update => UPDATE_ITEMS.len(),
            _ => DRAW_ITEMS.len(),
        }
    }

    /// The item that holds the value of `settings`, if the list has one.
    pub(super) fn listed(self, settings: &Settings) -> Option<usize> {
        let frame = &settings.frame;
        match self {
            RateList::Draw => DRAW_ITEMS.iter().position(|i| i.rate == frame.draw),
            RateList::MenuDraw => DRAW_ITEMS.iter().position(|i| i.rate == frame.menu_draw),
            RateList::Update => UPDATE_ITEMS
                .iter()
                .position(|(hz, _)| *hz == frame.update_hz),
        }
    }

    /// The least number the field of this rate takes; the most is the limiter's.
    pub(super) fn min_hz(self) -> f64 {
        match self {
            RateList::Update => MIN_UPDATE_HZ,
            _ => MIN_FRAME_HZ,
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

impl Rows {
    /// The item the list of `rate` shows: "Custom" for a value the list does not have, and
    /// while the player's pick of it stands.
    pub(super) fn selected_rate(&self, rate: RateList, settings: &Settings) -> usize {
        rate.listed(settings)
            .filter(|_| self.custom_rates.get() & rate.bit() == 0)
            .unwrap_or_else(|| rate.custom())
    }

    /// Puts item `index` of the list of `rate` into `settings`. "Custom" turns a rate that
    /// follows the display or no limit into a fixed rate and keeps a number.
    pub(super) fn choose_rate(&self, rate: RateList, settings: &mut Settings, index: usize) {
        if index > rate.custom() {
            return;
        }
        let custom = index == rate.custom();
        let bits = self.custom_rates.get() & !rate.bit();
        self.custom_rates
            .set(bits | if custom { rate.bit() } else { 0 });
        let refresh = self.refresh_hz();
        if rate == RateList::Update {
            if let Some((hz, _)) = UPDATE_ITEMS.get(index) {
                settings.frame.update_hz = *hz;
            }
            return;
        }
        let value = match rate {
            RateList::Draw => &mut settings.frame.draw,
            _ => &mut settings.frame.menu_draw,
        };
        if let Some(item) = DRAW_ITEMS.get(index) {
            *value = item.rate;
        } else {
            *value = match *value {
                DrawRate::Refresh(_) | DrawRate::Vrr => DrawRate::Hz(value.hz(refresh).round()),
                DrawRate::Unlimited => DrawRate::Hz(1000.0),
                fixed => fixed,
            };
        }
    }

    /// Keeps "Custom" chosen when its field is given a value the list has.
    pub(super) fn hold_custom(&self, rate: RateList, settings: &Settings) {
        if self.selected_rate(rate, settings) == rate.custom() {
            self.custom_rates.set(self.custom_rates.get() | rate.bit());
        }
    }

    /// Forgets the player's picks of "Custom": the lists show what the settings hold.
    pub(in crate::shell) fn forget_custom_rates(&self) {
        self.custom_rates.set(0);
    }

    /// The control of the list of `rate`.
    pub(super) fn rate_list(&self, rate: RateList, settings: &Settings) -> RowKind {
        RowKind::Dropdown {
            options: rate.custom() + 1,
            selected: self.selected_rate(rate, settings),
        }
    }

    /// The numbers of the frame rate items on the display shown, by item.
    pub(super) fn item_numbers(&self) -> [u32; LIVE_VALUES] {
        let refresh = self.refresh_hz();
        let mut numbers = [0; LIVE_VALUES];
        for (number, item) in numbers.iter_mut().zip(DRAW_ITEMS) {
            if item.number == Number::Display {
                *number = item.rate.hz(refresh).round() as u32;
            }
        }
        numbers
    }

    /// The control of the number field of `rate`.
    pub(super) fn rate_field(&self, rate: RateList, settings: &Settings) -> RowKind {
        let (min, max) = (rate.min_hz(), slam_engine::limiter::MAX_HZ);
        // A rate without a number (no limit) has no field shown.
        let value = self.rate_hz(rate, settings).round().clamp(min, max);
        RowKind::Field {
            min: min as u16,
            max: max as u16,
            value: value as u16,
        }
    }

    /// The field "Custom" shows when `value` was chosen on row `row`: where the caret goes.
    pub(in crate::shell) fn custom_field(&self, row: usize, value: RowValue) -> Option<usize> {
        let list = RateList::of_list(*Row::ALL.get(row)?)?;
        // The field stands under its list.
        (value == RowValue::Choice(list.custom())).then_some(row + 1)
    }

    /// The rate `rate`, hertz.
    pub(super) fn rate_hz(&self, rate: RateList, settings: &Settings) -> f64 {
        match rate {
            RateList::Draw => settings.frame.draw.hz(self.refresh_hz()),
            RateList::MenuDraw => settings.frame.menu_draw.hz(self.refresh_hz()),
            RateList::Update => settings.frame.update_hz,
        }
    }
}

/// The names of the items of the list of `rate`.
pub(super) fn item_names(localizer: &Localizer, rate: RateList) -> Vec<String> {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let named = |key: &str, times: i64, value: i64| {
        let mut args = FluentArgs::new();
        args.set("times", times);
        args.set("value", value);
        localizer.format(key, Some(&args)).into_owned()
    };
    let mut names: Vec<String> = match rate {
        RateList::Update => UPDATE_ITEMS
            .iter()
            .map(|(hz, _)| named("settings-option-hz", 0, *hz as i64))
            .collect(),
        _ => DRAW_ITEMS
            .iter()
            .map(|item| match item.rate {
                DrawRate::Refresh(times) => named(item.name, i64::from(times), 0),
                DrawRate::Hz(hz) => named(item.name, 0, hz as i64),
                DrawRate::Unlimited | DrawRate::Vrr => text(item.name),
            })
            .collect(),
    };
    names.push(text("settings-frame-rate-custom-item"));
    names
}

/// What the items of the list of `rate` say besides their names.
pub(super) fn item_notes(localizer: &Localizer, rate: RateList) -> OptionNotes {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let item = |key: &str, value: NoteValue| OptionNote {
        note: text(key),
        value,
        closed: String::new(),
    };
    let mut args = FluentArgs::new();
    args.set("min", rate.min_hz() as i64);
    args.set("max", slam_engine::limiter::MAX_HZ as i64);
    let custom = OptionNote {
        note: localizer
            .format("settings-frame-rate-note-custom", Some(&args))
            .into_owned(),
        value: NoteValue::None,
        closed: text("settings-frame-rate-custom"),
    };
    let mut items: Vec<OptionNote> = match rate {
        RateList::Update => UPDATE_ITEMS
            .iter()
            .map(|(_, note)| item(note, NoteValue::None))
            .collect(),
        _ => DRAW_ITEMS
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let value = match entry.number {
                    // Under the item's own index in [`Rows::item_numbers`].
                    Number::Display => NoteValue::Live(index as u8),
                    Number::Infinity => NoteValue::Text(text("settings-rate-infinity")),
                    Number::InName => NoteValue::None,
                };
                item(entry.note, value)
            })
            .collect(),
    };
    items.push(custom);
    OptionNotes {
        items,
        unit: text("settings-unit-fps"),
    }
}

#[cfg(test)]
mod tests;
