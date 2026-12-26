use super::*;

fn acronyms(set: &ModSet) -> Vec<&str> {
    set.mods().iter().map(GameplayMod::acronym).collect()
}

fn difficulty() -> Difficulty {
    Difficulty {
        drain_rate: 5.0,
        circle_size: 4.0,
        overall_difficulty: 8.0,
        approach_rate: 9.0,
        slider_multiplier: 1.4,
        slider_tick_rate: 1.0,
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu.Tests/OsuLegacyModConversionTest.cs
#[test]
fn legacy_bitmask_converts_like_lazer() {
    use legacy::*;
    let cases: &[(u32, &[&str])] = &[
        (NO_FAIL, &["NF"]),
        (EASY, &["EZ"]),
        (TOUCH_DEVICE, &["TD"]),
        (HIDDEN, &["HD"]),
        (HARD_ROCK, &["HR"]),
        (SUDDEN_DEATH, &["SD"]),
        (DOUBLE_TIME, &["DT"]),
        (RELAX, &["RX"]),
        (HALF_TIME, &["HT"]),
        (FLASHLIGHT, &["FL"]),
        (AUTOPLAY, &["AT"]),
        (SPUN_OUT, &["SO"]),
        (AUTOPILOT, &["AP"]),
        (TARGET, &["TP"]),
        (HARD_ROCK | DOUBLE_TIME, &["DT", "HR"]),
        (SCORE_V2, &["SV2"]),
        (CINEMA, &["CN"]),
        (CINEMA | AUTOPLAY, &["CN"]),
        (NIGHTCORE, &["NC"]),
        (NIGHTCORE | DOUBLE_TIME, &["NC"]),
        (PERFECT, &["PF"]),
        (PERFECT | SUDDEN_DEATH, &["PF"]),
    ];
    for (mask, expected) in cases {
        assert_eq!(
            acronyms(&ModSet::from_legacy(*mask)),
            *expected,
            "mask {mask:#x}"
        );
    }

    // Bits lazer does not convert for osu!standard: keys, Fade In, Random, Mirror.
    assert!(
        ModSet::from_legacy((1 << 15) | (1 << 20) | (1 << 21) | (1 << 30))
            .mods()
            .is_empty()
    );

    // The order of the yields in `ConvertFromLegacyMods`.
    let all = ModSet::from_legacy(u32::MAX);
    assert_eq!(
        acronyms(&all),
        [
            "NC", "PF", "AP", "CN", "EZ", "FL", "HT", "HR", "HD", "NF", "RX", "SO", "TP", "TD",
            "SV2"
        ]
    );
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu.Tests/OsuLegacyModConversionTest.cs (TestToLegacy)
#[test]
fn mods_convert_to_the_legacy_bitmask_like_lazer() {
    use legacy::*;
    let set = |acronyms: &[&str]| {
        ModSet::new(acronyms.iter().map(|a| Mod::from_acronym(a)).collect()).unwrap()
    };
    let cases: &[(&[&str], u32)] = &[
        (&["NF"], NO_FAIL),
        (&["EZ"], EASY),
        (&["TD"], TOUCH_DEVICE),
        (&["HD"], HIDDEN),
        (&["HR"], HARD_ROCK),
        (&["SD"], SUDDEN_DEATH),
        (&["DT"], DOUBLE_TIME),
        (&["RX"], RELAX),
        (&["HT"], HALF_TIME),
        (&["FL"], FLASHLIGHT),
        (&["AT"], AUTOPLAY),
        (&["SO"], SPUN_OUT),
        (&["AP"], AUTOPILOT),
        (&["TP"], TARGET),
        (&["HR", "DT"], HARD_ROCK | DOUBLE_TIME),
        (&["SV2"], SCORE_V2),
        (&["CN"], CINEMA | AUTOPLAY),
        (&["NC"], NIGHTCORE | DOUBLE_TIME),
        (&["PF"], PERFECT | SUDDEN_DEATH),
        // No bit: lazer converts by mod type.
        (&["CL", "DC", "TC", "DA", "MR"], 0),
    ];
    for (acronyms, mask) in cases {
        assert_eq!(set(acronyms).to_legacy(), *mask, "{acronyms:?}");
    }
    // A custom speed keeps the bit.
    let mut dt = Mod::from_acronym("DT");
    if let Mod::DoubleTime(rate) = &mut dt {
        rate.speed_change = 1.2;
    }
    assert_eq!(ModSet::new(vec![dt]).unwrap().to_legacy(), DOUBLE_TIME);
}

#[test]
fn stable_replays_get_classic() {
    let mask = legacy::HIDDEN | legacy::DOUBLE_TIME;
    let stable = ModSet::from_replay_parts(20_240_101, mask, None).unwrap();
    assert_eq!(acronyms(&stable), ["DT", "HD", "CL"]);
    assert_eq!(
        stable.get("CL"),
        Some(&Mod::Classic(ClassicSettings::default()))
    );

    // A lazer replay without a block keeps the bitmask only.
    let lazer = ModSet::from_replay_parts(FIRST_LAZER_VERSION, mask, None).unwrap();
    assert_eq!(acronyms(&lazer), ["DT", "HD"]);
}

#[test]
fn score_block_replaces_bitmask() {
    let info = ScoreInfo::from_json(
        r#"{"mods":[{"acronym":"HT","settings":{"speed_change":0.6,"adjust_pitch":true}},{"acronym":"XX","settings":{"a":1}}]}"#,
    )
    .unwrap();
    let set = ModSet::from_replay_parts(30_000_016, legacy::HARD_ROCK, Some(&info)).unwrap();
    assert_eq!(acronyms(&set), ["HT", "XX"]);
    assert_eq!(
        set.mods()[0],
        Mod::HalfTime(RateAdjust {
            speed_change: 0.6,
            adjust_pitch: true
        })
    );
    assert!(!set.is_supported());
    // Unknown mods keep their settings for writing back.
    assert_eq!(set.to_api(), info.mods);
}

#[test]
fn duplicate_acronyms_are_rejected() {
    let api = [
        Mod::from_acronym("DT").to_api(),
        Mod::from_acronym("DT").to_api(),
    ];
    assert!(matches!(ModSet::from_api(&api), Err(ModError::Duplicate(a)) if a == "DT"));
}

#[test]
fn settings_round_trip_through_api() {
    let mods = [
        Mod::DoubleTime(RateAdjust {
            speed_change: 1.35,
            adjust_pitch: true,
        }),
        Mod::Nightcore { speed_change: 1.2 },
        Mod::Easy {
            retries: 0,
            lives_used: 0,
        },
        Mod::Hidden {
            only_fade_approach_circles: true,
        },
        Mod::Classic(ClassicSettings {
            classic_note_lock: false,
            ..ClassicSettings::default()
        }),
    ];
    for m in mods {
        let api = m.to_api();
        assert!(!api.settings.is_empty());
        assert_eq!(Mod::from_api(&api), m);
    }

    // Defaults are not written, as in lazer's `APIMod(Mod)`.
    for acronym in ["NF", "EZ", "HT", "DC", "HR", "DT", "NC", "HD", "TC", "CL"] {
        let m = Mod::from_acronym(acronym);
        assert!(m.is_supported());
        assert!(m.uses_default_configuration(), "{acronym}");
        assert_eq!(m.to_api().acronym, acronym);
    }

    let dc = Mod::Classic(ClassicSettings {
        classic_health: false,
        ..ClassicSettings::default()
    });
    assert_eq!(
        dc.settings(),
        [("classic_health".to_owned(), SettingValue::Bool(false))]
    );
}

#[test]
fn unknown_keys_and_bad_values_keep_defaults() {
    let mut m = Mod::from_acronym("DT");
    assert!(!m.set_setting("speed", &SettingValue::Float(1.2)));
    assert!(!m.set_setting("speed_change", &SettingValue::Null));
    assert!(!m.set_setting("adjust_pitch", &SettingValue::String("yes".into())));
    assert_eq!(m, Mod::from_acronym("DT"));

    // Classic's last two settings are plain `Bindable<bool>`, which reject "1".
    let mut cl = Mod::from_acronym("CL");
    assert!(cl.set_setting("classic_note_lock", &SettingValue::String("0".into())));
    assert!(!cl.set_setting("classic_health", &SettingValue::String("0".into())));
    let Mod::Classic(c) = cl else { unreachable!() };
    assert!(!c.classic_note_lock && c.classic_health);
}

#[test]
fn rate_and_pitch() {
    let rate = |m: Mod| m.rate().unwrap();
    assert_eq!(
        rate(Mod::DoubleTime(RateAdjust {
            speed_change: 1.5,
            adjust_pitch: false
        })),
        RateChange {
            rate: 1.5,
            frequency: 1.0
        }
    );
    assert_eq!(
        rate(Mod::HalfTime(RateAdjust {
            speed_change: 0.6,
            adjust_pitch: true
        })),
        RateChange {
            rate: 0.6,
            frequency: 0.6
        }
    );
    assert_eq!(
        rate(Mod::Nightcore { speed_change: 1.2 }),
        RateChange {
            rate: 1.2,
            frequency: 1.5
        }
    );
    assert_eq!(
        rate(Mod::Daycore { speed_change: 0.9 }),
        RateChange {
            rate: 0.9,
            frequency: 0.75
        }
    );
    assert_eq!(Mod::HardRock.rate(), None);

    let set = ModSet::from_legacy(legacy::NIGHTCORE | legacy::HIDDEN);
    assert_eq!(
        set.rate(),
        RateChange {
            rate: 1.5,
            frequency: 1.5
        }
    );
    assert_eq!(
        ModSet::default().rate(),
        RateChange {
            rate: 1.0,
            frequency: 1.0
        }
    );
}

#[test]
fn no_fail_prevents_failing() {
    let mut health = 0.0;
    assert!(!ModSet::from_legacy(legacy::NO_FAIL | legacy::HIDDEN).perform_fail(&mut health));
    assert_eq!(health, 0.0);
    assert!(ModSet::default().perform_fail(&mut health));
}

#[test]
fn easy_refills_health_with_each_extra_life() {
    let mut mods = ModSet::from_legacy(legacy::HIDDEN | legacy::EASY);
    let before = mods.clone();
    for _ in 0..2 {
        let mut health = 0.0;
        assert!(!mods.perform_fail(&mut health));
        assert_eq!(health, 1.0);
    }
    let mut health = 0.0;
    assert!(mods.perform_fail(&mut health));
    assert_eq!(health, 0.0);

    // Used lives are not a setting: the API form and the score multiplier stay the same.
    assert_eq!(mods.to_api(), before.to_api());

    let mut none = ModSet::new(vec![Mod::Easy {
        retries: 0,
        lives_used: 0,
    }])
    .expect("one mod");
    assert!(none.perform_fail(&mut health));
}

#[test]
fn acronyms_ignore_letter_case() {
    assert_eq!(Mod::from_acronym("dt"), Mod::from_acronym("DT"));
    assert_eq!(Mod::from_acronym("dt").acronym(), "DT");
    assert_eq!(Mod::from_acronym("xx").acronym(), "xx");

    let api = [
        Mod::from_acronym("DT").to_api(),
        ApiMod {
            acronym: "dt".into(),
            ..ApiMod::default()
        },
    ];
    assert!(matches!(
        ModSet::from_api(&api),
        Err(ModError::Duplicate(_))
    ));
    let api = [
        ApiMod {
            acronym: "xx".into(),
            ..ApiMod::default()
        },
        ApiMod {
            acronym: "XX".into(),
            ..ApiMod::default()
        },
    ];
    assert!(matches!(
        ModSet::from_api(&api),
        Err(ModError::Duplicate(_))
    ));
}

#[test]
fn speed_defaults_allow_half_the_precision() {
    let dt = |speed_change| {
        Mod::DoubleTime(RateAdjust {
            speed_change,
            adjust_pitch: false,
        })
    };
    assert!(dt(1.504).uses_default_configuration());
    assert!(!dt(1.51).uses_default_configuration());
    assert!(
        Mod::Nightcore {
            speed_change: 1.4951
        }
        .uses_default_configuration()
    );
}

#[test]
fn set_multiplier_is_the_product_in_mod_order() {
    let difficulty = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &difficulty,
    };
    let v1 = MultiplierContext {
        version: MultiplierVersion::V1,
        ..v2
    };

    // HDHRDT, as stable writes it: DT, HR, HD.
    let set = ModSet::from_legacy(legacy::HIDDEN | legacy::HARD_ROCK | legacy::DOUBLE_TIME);
    let dt = multiplier::double_time_v2(1.5);
    assert_eq!(set.score_multiplier(&v2), 1.0 * dt * 1.09 * 1.04);
    assert_eq!(
        set.score_multiplier(&v1),
        1.0 * multiplier::rate_adjust_v1(1.5) * 1.06 * 1.06
    );
    assert_eq!(ModSet::default().score_multiplier(&v2), 1.0);

    // Score V2 counts as 1; Classic depends on its note lock in V2 only.
    let set = ModSet::from_replay_parts(20_240_101, legacy::SCORE_V2, None).unwrap();
    assert_eq!(set.score_multiplier(&v2), 0.985);
    assert_eq!(set.score_multiplier(&v1), 0.96);
    let cl = Mod::Classic(ClassicSettings {
        classic_note_lock: false,
        ..ClassicSettings::default()
    });
    assert_eq!(cl.score_multiplier(&v2), 0.96);

    // V1 gives Hidden 1.06 only with its default settings; Traceable counts in V2 only.
    assert_eq!(
        Mod::Hidden {
            only_fade_approach_circles: true
        }
        .score_multiplier(&v1),
        1.0
    );
    assert_eq!(Mod::Traceable.score_multiplier(&v1), 1.0);
    assert_eq!(Mod::Traceable.score_multiplier(&v2), 1.02);
    assert_eq!(Mod::NoFail.score_multiplier(&v1), 0.5);
    assert_eq!(
        Mod::Easy {
            retries: 2,
            lives_used: 0
        }
        .score_multiplier(&v1),
        0.5
    );
}

fn da(m: &Mod) -> DifficultyAdjustSettings {
    match m {
        Mod::DifficultyAdjust(d) => *d,
        _ => panic!("not DA: {m:?}"),
    }
}

#[test]
fn difficulty_adjust_reads_nullable_floats() {
    let mut m = Mod::from_acronym("DA");
    assert!(m.uses_default_configuration());

    assert!(m.set_setting("circle_size", &SettingValue::Float(4.2)));
    assert!(m.set_setting("approach_rate", &SettingValue::Int(-11)));
    assert!(m.set_setting("drain_rate", &SettingValue::String(" 12.5 ".into())));
    assert!(m.set_setting("overall_difficulty", &SettingValue::Bool(true)));
    let d = da(&m);
    assert_eq!(d.circle_size, Some(4.2_f64 as f32));
    // Clamped to the extended bounds even without `extended_limits`.
    assert_eq!(d.approach_rate, Some(-10.0));
    assert_eq!(d.drain_rate, Some(11.0));
    assert_eq!(d.overall_difficulty, Some(1.0));
    assert!(!d.extended_limits);

    // `null` and the empty string unset a value; garbage keeps it.
    assert!(m.set_setting("circle_size", &SettingValue::Null));
    assert!(m.set_setting("drain_rate", &SettingValue::String(String::new())));
    assert!(!m.set_setting("approach_rate", &SettingValue::String("fast".into())));
    let d = da(&m);
    assert_eq!((d.circle_size, d.drain_rate), (None, None));
    assert_eq!(d.approach_rate, Some(-10.0));

    // Circle Size has no extended minimum.
    assert!(m.set_setting("circle_size", &SettingValue::Float(-3.0)));
    assert_eq!(da(&m).circle_size, Some(0.0));
    assert!(m.set_setting("circle_size", &SettingValue::String("NaN".into())));
    assert!(da(&m).circle_size.unwrap().is_nan());
}

#[test]
fn mirror_reads_enum_names_and_numbers() {
    let read = |v: SettingValue| {
        let mut m = Mod::from_acronym("MR");
        m.set_setting("reflection", &v);
        match m {
            Mod::Mirror { reflection } => reflection,
            _ => unreachable!(),
        }
    };
    let s = |t: &str| SettingValue::String(t.into());
    assert_eq!(read(SettingValue::Int(1)), MirrorType::Vertical);
    assert_eq!(read(SettingValue::Int(2)), MirrorType::Both);
    assert_eq!(read(SettingValue::Int(7)), MirrorType::Undefined(7));
    assert_eq!(read(SettingValue::Float(2.0)), MirrorType::Both);
    assert_eq!(read(SettingValue::Float(1.5)), MirrorType::Horizontal);
    assert_eq!(read(SettingValue::Bool(true)), MirrorType::Horizontal);
    assert_eq!(read(SettingValue::Null), MirrorType::Horizontal);
    assert_eq!(read(s("Vertical")), MirrorType::Vertical);
    assert_eq!(read(s(" Both ")), MirrorType::Both);
    // Names are case-sensitive; a list combines its values.
    assert_eq!(read(s("vertical")), MirrorType::Horizontal);
    assert_eq!(read(s("Vertical, Both")), MirrorType::Undefined(3));
    assert_eq!(read(s(" 1 ")), MirrorType::Vertical);
    assert_eq!(read(s("-1")), MirrorType::Undefined(-1));
}

#[test]
fn map_mod_settings_round_trip_through_api() {
    let mods = [
        Mod::DifficultyAdjust(DifficultyAdjustSettings {
            circle_size: Some(8.3),
            approach_rate: Some(-5.5),
            drain_rate: None,
            overall_difficulty: Some(10.7),
            extended_limits: true,
        }),
        Mod::Mirror {
            reflection: MirrorType::Both,
        },
        Mod::Mirror {
            reflection: MirrorType::Undefined(9),
        },
    ];
    for m in mods {
        let api = m.to_api();
        assert!(!api.settings.is_empty());
        assert_eq!(Mod::from_api(&api), m);
    }

    // A float is written as the double of its shortest text, as Newtonsoft writes it.
    let m = Mod::DifficultyAdjust(DifficultyAdjustSettings {
        circle_size: Some(8.3),
        ..DifficultyAdjustSettings::default()
    });
    assert_eq!(
        m.settings(),
        [("circle_size".to_owned(), SettingValue::Float(8.3))]
    );
    for acronym in ["DA", "MR"] {
        assert!(Mod::from_acronym(acronym).uses_default_configuration());
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModHardRock.cs, osu.Game.Rulesets.Osu/Mods/OsuModEasy.cs
#[test]
fn difficulty_mods_change_settings() {
    let apply = |mods: &[Mod]| {
        let mut d = difficulty();
        for m in mods {
            m.apply_to_difficulty(&mut d);
        }
        (
            d.circle_size,
            d.approach_rate,
            d.drain_rate,
            d.overall_difficulty,
        )
    };

    assert_eq!(apply(&[Mod::HardRock]), (4.0 * 1.3, 10.0, 5.0 * 1.4, 10.0));
    assert_eq!(apply(&[Mod::from_acronym("EZ")]), (2.0, 4.5, 2.5, 4.0));
    // In mod order: Easy halves what Hard Rock raised.
    assert_eq!(
        apply(&[Mod::HardRock, Mod::from_acronym("EZ")]),
        (4.0 * 1.3 * 0.5, 5.0, 5.0 * 1.4 * 0.5, 5.0)
    );
    let mut da = Mod::from_acronym("DA");
    da.set_setting("approach_rate", &SettingValue::Float(10.5));
    da.set_setting("drain_rate", &SettingValue::Float(2.0));
    assert_eq!(apply(&[da.clone()]), (4.0, 10.5, 2.0, 8.0));
    assert_eq!(
        apply(&[da, Mod::HardRock]),
        (4.0 * 1.3, 10.0, 2.0 * 1.4, 10.0)
    );
    // Mirror changes no difficulty.
    assert_eq!(apply(&[Mod::from_acronym("MR")]), (4.0, 9.0, 5.0, 8.0));
}

#[test]
fn difficulty_adjust_multipliers() {
    let base = difficulty();
    let context = |version| MultiplierContext {
        version,
        difficulty_without_mods: &base,
    };
    let m = |settings| Mod::DifficultyAdjust(settings);

    let unchanged = m(DifficultyAdjustSettings::default());
    assert_eq!(
        unchanged.score_multiplier(&context(MultiplierVersion::V1)),
        0.5
    );
    assert_eq!(
        unchanged.score_multiplier(&context(MultiplierVersion::V2)),
        1.0
    );

    // 0.05x per 0.1 of change, per setting.
    let ar = m(DifficultyAdjustSettings {
        approach_rate: Some(9.3),
        ..DifficultyAdjustSettings::default()
    });
    let v2 = ar.score_multiplier(&context(MultiplierVersion::V2));
    assert!((v2 - 0.85).abs() < 1e-6, "{v2}");
    let far = m(DifficultyAdjustSettings {
        circle_size: Some(11.0),
        ..DifficultyAdjustSettings::default()
    });
    assert_eq!(far.score_multiplier(&context(MultiplierVersion::V2)), 0.1);
    assert_eq!(
        Mod::from_acronym("MR").score_multiplier(&context(MultiplierVersion::V2)),
        1.0
    );
}

fn set(acronyms: &str) -> ModSet {
    let mods = acronyms.split(' ').map(Mod::from_acronym).collect();
    ModSet::new(mods).unwrap()
}

fn compatible(acronyms: &str) -> bool {
    set(acronyms).check_compatible().is_ok()
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Utils/ModUtils.cs (CheckCompatibleSet)
#[test]
fn incompatible_mods_are_rejected_like_lazer() {
    // Every pair the lazer types list, in both orders.
    let pairs = [
        ("NF", "SD"),
        ("NF", "PF"),
        ("SD", "PF"),
        ("EZ", "HR"),
        ("EZ", "DA"),
        ("HR", "DA"),
        ("HR", "MR"),
        ("HD", "TC"),
        ("DT", "HT"),
        ("DT", "NC"),
        ("HT", "DC"),
        ("NC", "DC"),
        ("DT", "DC"),
        ("HT", "NC"),
        ("FL", "BL"),
        ("ST", "CL"),
        ("AC", "NF"),
        ("AC", "EZ"),
        ("AC", "PF"),
    ];
    for (a, b) in pairs {
        assert!(!compatible(&format!("{a} {b}")), "{a} {b}");
        assert!(!compatible(&format!("{b} {a}")), "{b} {a}");
        let (ma, mb) = (Mod::from_acronym(a), Mod::from_acronym(b));
        assert!(ma.conflicts_with(&mb) && mb.conflicts_with(&ma), "{a} {b}");
    }
    let (hd, hr) = (Mod::from_acronym("HD"), Mod::from_acronym("HR"));
    assert!(!hd.conflicts_with(&hr));
    assert!(hd.conflicts_with(&hd), "a mod goes with no copy of itself");
    // A mod SLAM lacks lists nothing: it conflicts only with itself, in any case.
    let (xx, lower) = (Mod::from_acronym("XX"), Mod::from_acronym("xx"));
    assert!(xx.conflicts_with(&lower));
    assert!(!xx.conflicts_with(&hd) && !hd.conflicts_with(&xx));
    let err = set("HD HR EZ").check_compatible().unwrap_err();
    assert!(matches!(&err, ModError::Incompatible(a, b) if a == "HR" && b == "EZ"));
    assert_eq!(err.to_string(), "mods HR and EZ are incompatible");
    // The offending pair need not come first or be adjacent.
    assert!(!compatible("HD NF CL PF"));
    assert!(!compatible("CL HD DT EZ NC"));
}

#[test]
fn compatible_sets_pass() {
    assert!(ModSet::default().check_compatible().is_ok());
    for acronyms in [
        "HD HR",
        "EZ HD SD",
        "NF EZ HD",
        "HR PF HD",
        "DT HD HR CL",
        "HT EZ NF",
        "TC DA MR",
        "NC HD SD",
        "DA HD",
        "MR EZ",
        "XX HR EZ2",
        "FL HD HR DT",
        "BL HD",
        "ST HR",
        "AC SD HD",
    ] {
        assert!(compatible(acronyms), "{acronyms}");
    }
}

fn selected(list: &[&str]) -> ModSet {
    ModSet::new(list.iter().map(|a| Mod::from_acronym(a)).collect()).unwrap()
}

/// The overlay's selection after toggling `acronym` in `old`: the active mods in column
/// order, as lazer's `updateFromInternalSelection` collects them.
fn toggle(old: &ModSet, acronym: &str) -> ModSet {
    let columns = [
        ModType::DifficultyReduction,
        ModType::DifficultyIncrease,
        ModType::Conversion,
    ];
    let selection: Vec<Mod> = columns
        .iter()
        .flat_map(|&ty| mods_for(ty))
        .filter(|&&a| (a == acronym) != old.get(a).is_some())
        .map(|a| Mod::from_acronym(a))
        .collect();
    let mut new = old.clone();
    new.apply_selection(&selection);
    new
}

#[test]
fn every_column_mod_is_supported_and_of_its_column_type() {
    for ty in [
        ModType::DifficultyReduction,
        ModType::DifficultyIncrease,
        ModType::Conversion,
        ModType::Automation,
        ModType::Fun,
        ModType::System,
    ] {
        for acronym in mods_for(ty).iter().chain(second_page_mods_for(ty)) {
            let m = Mod::from_acronym(acronym);
            assert!(m.is_supported(), "{acronym}");
            assert_eq!(m.mod_type(), ty, "{acronym}");
        }
    }
    assert_eq!(
        Mod::from_acronym("fl").mod_type(),
        ModType::DifficultyIncrease
    );
    assert_eq!(Mod::from_acronym("AT").mod_type(), ModType::Automation);
    assert_eq!(Mod::from_acronym("WU").mod_type(), ModType::Fun);
    assert_eq!(Mod::from_acronym("SV2").mod_type(), ModType::System);
    assert_eq!(Mod::from_acronym("XX").mod_type(), ModType::System);
}

#[test]
fn selecting_a_mod_drops_the_mods_it_conflicts_with() {
    let cases: &[(&[&str], &str, &[&str])] = &[
        (&[], "DT", &["DT"]),
        (&["DT"], "HT", &["HT"]),
        (&["HD", "DT"], "NC", &["HD", "NC"]),
        (&["EZ", "HD"], "HR", &["HD", "HR"]),
        (&["HR"], "EZ", &["EZ"]),
        (&["HR"], "DA", &["DA"]),
        (&["HR", "HD"], "MR", &["HD", "MR"]),
        (&["MR", "DA"], "HR", &["HR"]),
        (&["SD"], "PF", &["PF"]),
        (&["NF"], "SD", &["SD"]),
        (&["PF", "HD"], "NF", &["HD", "NF"]),
        (&["HD"], "TC", &["TC"]),
        // A kept mod follows the column order, the new one goes last.
        (&["HD", "EZ"], "CL", &["EZ", "HD", "CL"]),
    ];
    for &(old, added, expected) in cases {
        let new = toggle(&selected(old), added);
        assert_eq!(acronyms(&new), expected, "{old:?} + {added}");
        new.check_compatible().unwrap();
    }
}

#[test]
fn deselecting_a_mod_keeps_the_rest_in_column_order() {
    let new = toggle(&selected(&["HD", "DT", "EZ"]), "DT");
    assert_eq!(acronyms(&new), ["EZ", "HD"]);
}

#[test]
fn applying_a_selection_with_already_conflicting_mods_drops_both() {
    // Lazer's `CheckCompatibleSet` names both sides of a pair already in the set.
    let mut mods = selected(&["HR"]);
    let selection = [
        Mod::from_acronym("EZ"),
        Mod::from_acronym("HR"),
        Mod::from_acronym("DT"),
        Mod::from_acronym("HT"),
    ];
    mods.apply_selection(&selection);
    assert_eq!(acronyms(&mods), ["EZ", "HT"]);
}

#[test]
fn a_mod_with_other_settings_counts_as_added() {
    let mut old = selected(&["DT"]);
    let Mod::DoubleTime(rate) = Mod::from_acronym("DT") else {
        unreachable!()
    };
    let faster = Mod::DoubleTime(RateAdjust {
        speed_change: 1.75,
        ..rate
    });
    old.apply_selection(&[Mod::HardRock, faster.clone()]);
    assert_eq!(old.mods(), [Mod::HardRock, faster]);
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModExtensions.cs (AsOrdered)
#[test]
fn mods_are_ordered_by_type_then_acronym() {
    let mods = selected(&[
        "MR", "HD", "XX", "NF", "DT", "AT", "CL", "FL", "EZ", "WU", "AB",
    ]);
    let ordered: Vec<&str> = mods.ordered().map(GameplayMod::acronym).collect();
    assert_eq!(
        ordered,
        [
            "EZ", "NF", "DT", "FL", "HD", "CL", "MR", "AT", "WU", "AB", "XX"
        ]
    );
    assert_eq!(ModSet::default().ordered().count(), 0);
}

#[test]
fn a_mod_selected_twice_is_added_once() {
    let mut mods = ModSet::default();
    mods.apply_selection(&[Mod::HardRock, Mod::Traceable, Mod::HardRock]);
    assert_eq!(acronyms(&mods), ["HR", "TC"]);
}

#[test]
fn an_empty_selection_deselects_everything() {
    let mut mods = selected(&["HD", "DT", "FL"]);
    mods.apply_selection(&[]);
    assert!(mods.mods().is_empty());
}

#[test]
fn a_mod_slam_does_not_implement_takes_part_in_the_selection() {
    let mut mods = selected(&["WG"]);
    mods.apply_selection(&[Mod::from_acronym("WG"), Mod::from_acronym("HD")]);
    assert_eq!(acronyms(&mods), ["WG", "HD"]);
}

#[test]
#[should_panic(expected = "too many mods selected")]
fn a_selection_of_more_than_63_mods_panics() {
    let selection: Vec<Mod> = (0..64)
        .map(|i| Mod::from_acronym(&format!("X{i}")))
        .collect();
    ModSet::default().apply_selection(&selection);
}

#[test]
#[should_panic(expected = "two different mods with one acronym selected")]
fn a_selection_with_two_settings_of_one_mod_panics() {
    let mut mods = ModSet::default();
    mods.apply_selection(&[
        Mod::Hidden {
            only_fade_approach_circles: false,
        },
        Mod::Hidden {
            only_fade_approach_circles: true,
        },
    ]);
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV1.cs, OsuScoreMultiplierCalculatorV2.cs
#[test]
fn relax_and_autopilot_multiply_by_a_tenth_and_autoplay_by_one() {
    let difficulty = difficulty();
    for version in [MultiplierVersion::V1, MultiplierVersion::V2] {
        let context = MultiplierContext {
            version,
            difficulty_without_mods: &difficulty,
        };
        for (acronym, expected) in [("RX", 0.1), ("AP", 0.1), ("AT", 1.0)] {
            let set = ModSet::new(vec![Mod::from_acronym(acronym)]).unwrap();
            assert_eq!(set.score_multiplier(&context), expected, "{acronym}");
        }
    }
}

#[test]
fn automation_mods_are_built_in_and_exclude_each_other() {
    for acronym in ["AT", "RX", "AP"] {
        let m = Mod::from_acronym(acronym);
        assert!(m.is_supported(), "{acronym}");
        assert_eq!(m.acronym(), acronym);
        assert_eq!(m.mod_type(), ModType::Automation);
        assert!(ModSet::new(vec![m]).unwrap().has_automation());
    }
    for pair in [["AT", "RX"], ["AT", "AP"], ["RX", "AP"]] {
        let set = ModSet::new(pair.map(Mod::from_acronym).to_vec()).unwrap();
        assert!(set.check_compatible().is_err(), "{pair:?}");
    }
    let fine = ModSet::new(vec![Mod::from_acronym("RX"), Mod::from_acronym("HD")]).unwrap();
    assert!(fine.check_compatible().is_ok());
    assert!(!ModSet::new(vec![Mod::HardRock]).unwrap().has_automation());
    // Stable's bits come back as the mods.
    let set = ModSet::from_legacy(legacy::RELAX | legacy::AUTOPILOT);
    assert!(set.get("RX").is_some() && set.get("AP").is_some());
}

#[test]
fn blinds_combines_with_hidden_or_traceable_in_v2() {
    let difficulty = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &difficulty,
    };
    let v1 = MultiplierContext {
        version: MultiplierVersion::V1,
        ..v2
    };
    assert_eq!(set("BL").score_multiplier(&v2), 1.24);
    assert_eq!(set("HD BL").score_multiplier(&v2), 1.24);
    assert_eq!(set("BL HR TC").score_multiplier(&v2), 1.24 * 1.09);
    assert_eq!(set("HD BL").score_multiplier(&v1), 1.06 * 1.12);
    assert_eq!(set("FL").score_multiplier(&v1), 1.12);
    assert_eq!(set("FL").score_multiplier(&v2), 1.2);
    assert_eq!(set("ST AC").score_multiplier(&v2), 1.0);
    let mut fl = Mod::from_acronym("FL");
    assert!(fl.set_setting("follow_delay", &SettingValue::Int(240)));
    assert_eq!(fl.score_multiplier(&v1), 1.0);
}

#[test]
fn flashlight_silvers_the_rank_and_accuracy_challenge_restarts() {
    let fl = Mod::from_acronym("FL");
    assert_eq!(fl.adjust_rank(ScoreRank::X, 1.0), ScoreRank::XH);
    assert_eq!(fl.adjust_rank(ScoreRank::A, 0.9), ScoreRank::A);
    let mut ac = Mod::from_acronym("AC");
    assert!(!ac.restart_on_fail());
    assert!(ac.set_setting("restart", &SettingValue::Bool(true)));
    assert!(ac.restart_on_fail());
    assert_eq!(ModSet::from_legacy(legacy::FLASHLIGHT).mods(), &[fl]);
}

#[test]
fn strict_tracking_sliders_make_ticks_where_the_beat_length_turned_them_off() {
    // An inherited point with a NaN beat length turns the ticks off (`GenerateTicks`).
    let text = "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n0,NaN,4,2,0,100,0,0\n\n[HitObjects]\n0,192,1000,2,0,L|400:192,1,400\n";
    let ticks = |mods: &mut [Mod]| {
        let file = slam_formats::osu::decode_str(text).unwrap().beatmap;
        let map = Beatmap::from_file_with_mods(file, mods).unwrap();
        let OsuHitObjectKind::Slider(slider) = &map.hit_objects[0].kind else {
            panic!("a slider");
        };
        slider
            .nested
            .iter()
            .filter(|n| matches!(n.kind, crate::objects::NestedKind::Tick { .. }))
            .count()
    };
    assert_eq!(ticks(&mut []), 0);
    assert!(ticks(&mut [Mod::StrictTracking]) > 0);
}

#[test]
fn alternate_and_single_tap_exclude_each_other_and_the_automation() {
    let m = Mod::from_acronym;
    for (a, b) in [
        ("AL", "SG"),
        ("AL", "AT"),
        ("AL", "RX"),
        ("SG", "AT"),
        ("SG", "RX"),
    ] {
        assert!(m(a).conflicts_with(&m(b)), "{a} {b}");
        assert!(m(b).conflicts_with(&m(a)), "{b} {a}");
    }
    assert!(!m("AL").conflicts_with(&m("AP")));
    assert_eq!(m("AL").mod_type(), ModType::Conversion);
    assert_eq!(m("SG").mod_type(), ModType::Conversion);
    assert_eq!(
        second_page_mods_for(ModType::Conversion),
        ["TP", "RD", "AL", "SG"]
    );
    let set = ModSet::new(vec![m("AL"), m("HD")]).unwrap();
    assert_eq!(
        crate::rules::RulesOptions::for_mods(&set).input_block,
        Some(crate::rules::BlockKind::Alternate)
    );
}

/// Lazer's `TestSceneOsuModRandom` jump beatmap: circles alternating between the origin and
/// `spacing` to the right, eight a spacing, 300 ms apart on a 600 ms beat.
fn random_jumps() -> slam_formats::osu::Beatmap {
    let mut text = String::from(
        "osu file format v14\n\n[General]\nStackLeniency:0\n\n[Difficulty]\nApproachRate:8.5\n\n\
         [TimingPoints]\n0,600,4,2,0,100,1,0\n\n[HitObjects]\n",
    );
    let mut count = 0;
    for spacing in [100, 200, 300, 400] {
        for i in 0..8 {
            let x = if count % 2 == 0 { 0 } else { spacing };
            let kind = if i == 0 { 5 } else { 1 };
            text.push_str(&format!("{x},0,{},{kind},0\n", 300 * count));
            count += 1;
        }
    }
    slam_formats::osu::decode_str(&text).unwrap().beatmap
}

#[test]
fn random_moves_objects_by_its_seed_and_keeps_them_inside() {
    let positions = |seed: Option<i32>, sharpness: f32| {
        let mut random = Mod::Random(RandomSettings {
            seed,
            angle_sharpness: sharpness,
        });
        let map = Beatmap::from_file_with_mods(random_jumps(), std::slice::from_mut(&mut random))
            .unwrap();
        let Mod::Random(settings) = random else {
            unreachable!()
        };
        let positions: Vec<_> = map.hit_objects.iter().map(|o| o.position).collect();
        (positions, settings.seed)
    };
    let (first, seed) = positions(Some(1234), 7.0);
    assert_eq!(seed, Some(1234));
    assert_eq!(positions(Some(1234), 7.0).0, first);
    assert_ne!(positions(Some(4321), 7.0).0, first);
    assert_ne!(positions(Some(1234), 1.0).0, first);
    let plain = Beatmap::from_file(random_jumps()).unwrap();
    assert_ne!(
        first,
        plain
            .hit_objects
            .iter()
            .map(|o| o.position)
            .collect::<Vec<_>>()
    );
    let radius = plain.hit_objects[0].defaults.radius() as f32;
    for p in &first {
        assert!(p.x >= radius && p.x <= 512.0 - radius, "{p:?}");
        assert!(p.y >= radius && p.y <= 384.0 - radius, "{p:?}");
    }
    // A play without a seed picks one and keeps it.
    let (_, picked) = positions(None, 7.0);
    let picked = picked.expect("a seed");
    assert!(picked >= 0);
    assert_eq!(
        positions(Some(picked), 7.0).0,
        positions(Some(picked), 7.0).0
    );
}

#[test]
fn random_settings_round_trip_through_the_api() {
    let mut m = Mod::from_acronym("RD");
    assert!(m.uses_default_configuration());
    assert!(m.set_setting("seed", &SettingValue::Int(99)));
    assert!(m.set_setting("angle_sharpness", &SettingValue::Float(3.04)));
    assert_eq!(
        m.settings(),
        [
            ("angle_sharpness".to_owned(), SettingValue::Float(3.0)),
            ("seed".to_owned(), SettingValue::Int(99)),
        ]
    );
    assert!(m.set_setting("seed", &SettingValue::Null));
    assert!(m.set_setting("angle_sharpness", &SettingValue::Float(20.0)));
    let Mod::Random(settings) = m else {
        unreachable!()
    };
    assert_eq!(settings.seed, None);
    assert_eq!(settings.angle_sharpness, 10.0);
    assert_eq!(Mod::from_acronym("RD").mod_type(), ModType::Conversion);
}

/// Two combos of a slider and circles on a 500 ms beat, with a break between them.
fn practice_map() -> slam_formats::osu::Beatmap {
    let text = "osu file format v14\n\n[Difficulty]\nCircleSize:4\nApproachRate:9\n\
                SliderMultiplier:1\n\n[Events]\n2,3200,5800\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n\
                [HitObjects]\n100,100,1000,6,2,L|300:100,2,200\n200,200,2500,1,8\n\
                300,300,3000,1,0\n256,192,6000,5,4\n100,300,7000,1,0\n";
    slam_formats::osu::decode_str(text).unwrap().beatmap
}

#[test]
fn target_practice_puts_circles_on_the_beats() {
    let practice = |seed| {
        let mut tp = Mod::TargetPractice(TargetPracticeSettings {
            seed: Some(seed),
            metronome: true,
        });
        Beatmap::from_file_with_mods(practice_map(), std::slice::from_mut(&mut tp)).unwrap()
    };
    let map = practice(5);
    let times: Vec<f64> = map.hit_objects.iter().map(|o| o.start_time).collect();
    // Every beat from the first object to the last, but in the break and until the first
    // object after it.
    assert_eq!(
        times,
        [
            1000.0, 1500.0, 2000.0, 2500.0, 3000.0, 6000.0, 6500.0, 7000.0
        ]
    );
    assert!(
        map.hit_objects
            .iter()
            .all(|o| matches!(o.kind, OsuHitObjectKind::Circle))
    );
    // Two combos, numbered from 0.
    let combos: Vec<(bool, i32, i32)> = map
        .hit_objects
        .iter()
        .map(|o| {
            (
                o.new_combo,
                o.combo.combo_index,
                o.combo.index_in_current_combo,
            )
        })
        .collect();
    assert_eq!(combos[0], (true, 0, 0));
    assert_eq!(combos[4], (false, 0, 4));
    assert_eq!(combos[5], (true, 1, 0));
    assert!(map.hit_objects[4].combo.last_in_combo);
    // A beat inside the slider takes its nearest node's samples (lazer compares node
    // indices within its 1 ms timing precision, so every beat in a slider is on a node), a
    // circle's beat its samples, other beats the nearest object's without additions.
    assert_eq!(map.hit_objects[1].samples.len(), 2);
    assert_eq!(map.hit_objects[3].samples.len(), 2);
    assert_eq!(map.hit_objects[6].samples.len(), 1);
    // The approach rate halves.
    assert_eq!(map.difficulty.approach_rate, 4.5);
    let radius = map.hit_objects[0].defaults.radius() as f32;
    for o in &map.hit_objects {
        assert!(o.position.x >= radius && o.position.x <= 512.0 - radius);
        assert!(o.position.y >= radius && o.position.y <= 384.0 - radius);
    }
    let positions = |map: &Beatmap| {
        map.hit_objects
            .iter()
            .map(|o| o.position)
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&practice(5)), positions(&map));
    assert_ne!(positions(&practice(6)), positions(&map));
}

#[test]
fn target_practice_fails_on_a_miss_and_excludes_its_conflicts() {
    let m = Mod::from_acronym;
    for other in ["TC", "RD", "ST", "SD", "DA"] {
        assert!(m("TP").conflicts_with(&m(other)), "{other}");
    }
    assert!(!m("TP").conflicts_with(&m("HD")));
    let tp = m("TP");
    let judgement = |result| Judgement {
        object: crate::judgement::ObjectRef {
            index: 0,
            nested: None,
        },
        time: 0.0,
        result,
        max_result: HitResult::Great,
        keeps_combo: false,
    };
    assert!(tp.fail_condition(&judgement(HitResult::Miss), Target::Circle));
    assert!(!tp.fail_condition(&judgement(HitResult::Meh), Target::Circle));
    assert_eq!(tp.mod_type(), ModType::Conversion);
    let mut tp = m("TP");
    assert!(tp.set_setting("metronome", &SettingValue::Bool(false)));
    assert_eq!(
        tp.settings(),
        [("metronome".to_owned(), SettingValue::Bool(false))]
    );
}

#[test]
fn spun_out_is_an_automation_mod_for_the_player() {
    let m = Mod::from_acronym;
    assert_eq!(m("SO"), Mod::SpunOut);
    assert_eq!(m("SO").mod_type(), ModType::Automation);
    for other in ["AT", "AP", "TP"] {
        assert!(m("SO").conflicts_with(&m(other)), "{other}");
        assert!(m(other).conflicts_with(&m("SO")), "{other}");
    }
    assert!(!m("SO").conflicts_with(&m("RX")));
    let set = ModSet::new(vec![m("SO")]).unwrap();
    assert_eq!(set.to_legacy(), 1 << 12);
    assert_eq!(ModSet::from_legacy(1 << 12), set);
    assert!(crate::rules::RulesOptions::for_mods(&set).spun_out);
    let base = difficulty();
    let multiplier = |version| {
        m("SO").score_multiplier(&MultiplierContext {
            version,
            difficulty_without_mods: &base,
        })
    };
    assert_eq!(multiplier(MultiplierVersion::V1), 0.9);
    assert_eq!(multiplier(MultiplierVersion::V2), 0.95);
}

#[test]
fn cinema_is_an_autoplay_that_cannot_fail() {
    let m = Mod::from_acronym;
    assert_eq!(m("CN"), Mod::Cinema);
    assert_eq!(m("CN").mod_type(), ModType::Automation);
    assert_eq!(second_page_mods_for(ModType::Automation), ["CN", "SO"]);
    for other in ["AT", "RX", "NF", "SD", "PF", "AC", "AP", "SO", "AL", "SG"] {
        assert!(m("CN").conflicts_with(&m(other)), "{other}");
        assert!(m(other).conflicts_with(&m("CN")), "{other}");
    }
    for other in ["HD", "DT", "FL", "TP", "EZ"] {
        assert!(!m("CN").conflicts_with(&m(other)), "{other}");
    }
    let mut set = ModSet::new(vec![m("DT"), m("CN")]).unwrap();
    assert!(set.is_autoplay() && set.is_cinema() && set.has_automation());
    assert!(!set.perform_fail(&mut 0.0));
    assert_eq!(ModSet::from_legacy(set.to_legacy()).mods(), set.mods());
    let autoplay = ModSet::new(vec![m("AT")]).unwrap();
    assert!(autoplay.is_autoplay() && !autoplay.is_cinema());
}

#[test]
fn spun_out_is_lazer_only_and_cinema_is_in_both_profiles() {
    use crate::profile::RulesProfile;
    use crate::rules::RulesOptions;
    assert!(!RulesProfile::Stable.offers_mod("SO"));
    assert!(RulesProfile::Lazer.offers_mod("SO"));
    assert!(RulesProfile::Stable.offers_mod("CN"));
    let set = ModSet::new(vec![Mod::from_acronym("SO")]).unwrap();
    assert!(RulesOptions::for_profile(RulesProfile::Lazer, &set).spun_out);
    assert!(!RulesOptions::for_profile(RulesProfile::Stable, &set).spun_out);
}

#[test]
fn system_mods_are_known_but_not_offered() {
    let m = Mod::from_acronym;
    assert_eq!(m("TD"), Mod::TouchDevice);
    assert_eq!(m("SV2"), Mod::ScoreV2);
    for acronym in ["TD", "SV2"] {
        assert_eq!(m(acronym).mod_type(), ModType::System);
    }
    assert!(second_page_mods_for(ModType::System).is_empty());
    for other in ["AT", "CN", "AP"] {
        assert!(m("TD").conflicts_with(&m(other)), "{other}");
        assert!(m(other).conflicts_with(&m("TD")), "{other}");
    }
    assert!(!m("TD").conflicts_with(&m("RX")));
    let td = ModSet::from_legacy(legacy::TOUCH_DEVICE);
    assert_eq!(td.mods(), [Mod::TouchDevice]);
    assert!(td.is_supported());
    assert_eq!(td.to_legacy(), legacy::TOUCH_DEVICE);
    let sv2 = ModSet::from_legacy(legacy::SCORE_V2);
    assert_eq!(sv2.mods(), [Mod::ScoreV2]);
    assert!(!sv2.is_supported());
}

#[test]
fn approach_different_no_scope_and_synesthesia() {
    let m = Mod::from_acronym;
    for acronym in ["AD", "NS", "SY"] {
        assert_eq!(m(acronym).mod_type(), ModType::Fun);
        assert!(m(acronym).is_supported());
    }
    // Approach Different needs the approach circles that Hidden and Target Practice hide.
    for other in ["HD", "TP"] {
        assert!(m("AD").conflicts_with(&m(other)), "{other}");
        assert!(m(other).conflicts_with(&m("AD")), "{other}");
    }
    assert!(!m("AD").conflicts_with(&m("TC")));
    // Settings: scale goes to its precision and bounds, style by name or number.
    let mut ad = m("AD");
    assert!(ad.set_setting("scale", &SettingValue::Float(2.26)));
    assert!(ad.set_setting("style", &SettingValue::String("Decelerate2".into())));
    let Mod::ApproachDifferent(a) = ad else {
        panic!()
    };
    assert_eq!(a.scale, 2.3);
    assert_eq!(a.style, AnimationStyle::Decelerate2);
    assert_eq!(
        ad.settings(),
        [
            ("scale".to_owned(), SettingValue::Float(2.3)),
            ("style".to_owned(), SettingValue::Int(8)),
        ]
    );
    assert_eq!(Mod::from_api(&ad.to_api()), ad);
    let mut ns = m("NS");
    assert!(ns.set_setting("hidden_combo_count", &SettingValue::Int(99)));
    assert_eq!(
        ns,
        Mod::NoScope {
            hidden_combo_count: 50
        }
    );
    assert!(m("NS").settings().is_empty());
    let base = difficulty();
    let multiplier = |mod_: Mod, version| {
        mod_.score_multiplier(&MultiplierContext {
            version,
            difficulty_without_mods: &base,
        })
    };
    assert_eq!(multiplier(m("AD"), MultiplierVersion::V2), 0.7);
    assert_eq!(multiplier(m("AD"), MultiplierVersion::V1), 1.0);
    assert_eq!(multiplier(m("SY"), MultiplierVersion::V2), 0.99);
    assert_eq!(multiplier(m("SY"), MultiplierVersion::V1), 0.8);
    assert_eq!(multiplier(m("NS"), MultiplierVersion::V2), 1.0);
}

#[test]
fn grow_deflate_and_spin_in() {
    let m = Mod::from_acronym;
    assert_eq!(
        second_page_mods_for(ModType::Fun),
        [
            "TR", "WG", "SI", "GR", "DF", "WU", "WD", "BR", "AD", "MU", "NS", "MG", "RP", "AS",
            "FR", "BU", "SY", "DP", "BM"
        ]
    );
    // They hide the approach circles that Traceable and Approach Different need.
    for a in ["SI", "GR", "DF"] {
        for b in ["TC", "AD"] {
            assert!(
                m(a).conflicts_with(&m(b)) && m(b).conflicts_with(&m(a)),
                "{a} {b}"
            );
        }
    }
    assert!(m("GR").conflicts_with(&m("DF")) && m("SI").conflicts_with(&m("GR")));
    assert!(m("SI").conflicts_with(&m("HD")) && m("HD").conflicts_with(&m("SI")));
    assert!(!m("GR").conflicts_with(&m("HD")) && !m("GR").conflicts_with(&m("TP")));
    let mut df = m("DF");
    assert!(df.set_setting("start_scale", &SettingValue::Float(3.04)));
    assert_eq!(df, Mod::Deflate { start_scale: 3.0 });
    assert_eq!(
        df.settings(),
        [("start_scale".to_owned(), SettingValue::Float(3.0))]
    );
    let mut gr = m("GR");
    assert!(gr.set_setting("start_scale", &SettingValue::Float(1.5)));
    assert_eq!(gr, Mod::Grow { start_scale: 0.99 });
    let base = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &base,
    };
    // 0.02 off for each step of the start scale above 2.
    assert!((df.score_multiplier(&v2) - 0.98).abs() < 1e-9);
    // Hidden with Deflate or Grow: Hidden's multiplier as if timing were shown otherwise.
    let hd_df = ModSet::new(vec![m("HD"), df.clone()]).unwrap();
    let expected = multiplier::hidden_v2(false, true) * df.score_multiplier(&v2);
    assert!((hd_df.score_multiplier(&v2) - expected).abs() < 1e-12);
    let hd_gr = ModSet::new(vec![m("GR"), m("HD")]).unwrap();
    assert_eq!(
        hd_gr.score_multiplier(&v2),
        multiplier::hidden_v2(false, true)
    );
    // Blinds takes Hidden first.
    let hd_bl_gr = ModSet::new(vec![m("HD"), m("BL"), m("GR")]).unwrap();
    assert_eq!(hd_bl_gr.score_multiplier(&v2), BLINDS_V2);
}

#[test]
fn transform_and_wiggle() {
    let m = Mod::from_acronym;
    assert_eq!(m("TR").mod_type(), ModType::Fun);
    assert_eq!(m("WG").acronym(), "WG");
    assert!(m("TR").conflicts_with(&m("WG")) && m("WG").conflicts_with(&m("TR")));
    // Wiggle and Autoplay list each other; Cinema is no `OsuModAutoplay`.
    assert!(m("WG").conflicts_with(&m("AT")) && m("AT").conflicts_with(&m("WG")));
    assert!(!m("WG").conflicts_with(&m("CN")) && !m("CN").conflicts_with(&m("WG")));
    assert!(!m("TR").conflicts_with(&m("GR")) && !m("WG").conflicts_with(&m("SI")));
    // A fresh strength is the default re-applied through the `float` precision.
    let mut wg = m("WG");
    assert_eq!(
        wg,
        Mod::Wiggle {
            strength: 1.00000001490116
        }
    );
    assert!(wg.settings().is_empty());
    assert!(wg.set_setting("strength", &SettingValue::Float(1.2)));
    assert_eq!(
        wg,
        Mod::Wiggle {
            strength: 1.200000017881392
        }
    );
    assert_eq!(
        wg.settings(),
        [(
            "strength".to_owned(),
            SettingValue::Float(1.200000017881392)
        )]
    );
    assert!(wg.set_setting("strength", &SettingValue::Float(5.0)));
    assert_eq!(wg, Mod::Wiggle { strength: 2.0 });
    let base = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &base,
    };
    let v1 = MultiplierContext {
        version: MultiplierVersion::V1,
        difficulty_without_mods: &base,
    };
    for a in ["TR", "WG"] {
        assert_eq!(m(a).score_multiplier(&v1), 1.0);
        assert_eq!(m(a).score_multiplier(&v2), 1.0);
    }
    // Hidden with Wiggle: Hidden's multiplier as if timing were shown otherwise.
    let hd_wg = ModSet::new(vec![m("WG"), m("HD")]).unwrap();
    assert_eq!(
        hd_wg.score_multiplier(&v2),
        multiplier::hidden_v2(false, true)
    );
}

#[test]
fn magnetised_and_repel() {
    let m = Mod::from_acronym;
    assert_eq!(
        second_page_mods_for(ModType::Fun),
        [
            "TR", "WG", "SI", "GR", "DF", "WU", "WD", "BR", "AD", "MU", "NS", "MG", "RP", "AS",
            "FR", "BU", "SY", "DP", "BM"
        ]
    );
    assert!(m("MG").conflicts_with(&m("RP")));
    for a in ["MG", "RP"] {
        for b in ["AP", "AT", "CN", "TR", "WG"] {
            assert!(
                m(a).conflicts_with(&m(b)) && m(b).conflicts_with(&m(a)),
                "{a} {b}"
            );
        }
    }
    assert!(m("MG").conflicts_with(&m("RX")) && !m("RP").conflicts_with(&m("RX")));
    let mut mg = m("MG");
    assert!(mg.set_setting("attraction_strength", &SettingValue::Float(0.73)));
    assert_eq!(
        mg,
        Mod::Magnetised {
            attraction_strength: 0.75
        }
    );
    assert_eq!(
        mg.settings(),
        [(
            "attraction_strength".to_owned(),
            SettingValue::Float(super::float_setting(0.75))
        )]
    );
    assert!(m("RP").settings().is_empty());
    let base = difficulty();
    let v1 = MultiplierContext {
        version: MultiplierVersion::V1,
        difficulty_without_mods: &base,
    };
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &base,
    };
    assert_eq!(m("MG").score_multiplier(&v1), 0.5);
    assert_eq!(m("RP").score_multiplier(&v1), 1.0);
    // 0.7 − 0.6 × the strength.
    assert!((mg.score_multiplier(&v2) - (0.7 - 0.75 * 0.6)).abs() < 1e-9);
    let hd_rp = ModSet::new(vec![m("HD"), m("RP")]).unwrap();
    assert_eq!(
        hd_rp.score_multiplier(&v2),
        multiplier::hidden_v2(false, true)
    );
}

#[test]
fn freeze_frame() {
    let m = Mod::from_acronym;
    for b in ["AD", "TR", "HD"] {
        assert!(
            m("FR").conflicts_with(&m(b)) && m(b).conflicts_with(&m("FR")),
            "{b}"
        );
    }
    assert!(!m("FR").conflicts_with(&m("GR")));
    let base = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &base,
    };
    assert_eq!(m("FR").score_multiplier(&v2), 1.0);
    // Flashlight with Freeze Frame: half of Flashlight's bonus.
    let fl = m("FL");
    let fl_fr = ModSet::new(vec![m("FR"), fl.clone()]).unwrap();
    let expected = 1.0 + (fl.score_multiplier(&v2) - 1.0) / 2.0;
    assert!((fl_fr.score_multiplier(&v2) - expected).abs() < 1e-12);
}

#[test]
fn barrel_roll() {
    let m = Mod::from_acronym;
    let mut br = m("BR");
    assert!(br.settings().is_empty());
    assert!(br.set_setting("spin_speed", &SettingValue::Float(3.333)));
    assert!(br.set_setting("direction", &SettingValue::Int(1)));
    assert_eq!(
        br,
        Mod::BarrelRoll {
            spin_speed: 3.33,
            direction: 1
        }
    );
    assert_eq!(
        br.settings(),
        [
            ("spin_speed".to_owned(), SettingValue::Float(3.33)),
            ("direction".to_owned(), SettingValue::Int(1)),
        ]
    );
    assert!(br.set_setting("spin_speed", &SettingValue::Float(20.0)));
    assert!(matches!(br, Mod::BarrelRoll { spin_speed, .. } if spin_speed == 12.0));
    let base = difficulty();
    for version in [MultiplierVersion::V1, MultiplierVersion::V2] {
        let ctx = MultiplierContext {
            version,
            difficulty_without_mods: &base,
        };
        assert_eq!(m("BR").score_multiplier(&ctx), 1.0);
    }
    // Half a turn a minute: a quarter turn at 30 s, clockwise unless counterclockwise.
    assert_eq!(super::barrel_roll_rotation(0.5, 0, 30_000.0), 90.0);
    assert_eq!(super::barrel_roll_rotation(0.5, 1, 30_000.0), -90.0);
}

#[test]
fn bubbles() {
    let m = Mod::from_acronym;
    for b in ["BR", "MG", "RP"] {
        assert!(
            m("BU").conflicts_with(&m(b)) && m(b).conflicts_with(&m("BU")),
            "{b}"
        );
    }
    assert!(m("BU").settings().is_empty());
    let base = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &base,
    };
    assert_eq!(m("BU").score_multiplier(&v2), 1.0);
}

#[test]
fn depth() {
    let m = Mod::from_acronym;
    for b in [
        "AT", "MG", "RP", "FR", "HD", "TC", "TP", "SI", "GR", "DF", "TR", "WG",
    ] {
        assert!(
            m("DP").conflicts_with(&m(b)) && m(b).conflicts_with(&m("DP")),
            "{b}"
        );
    }
    assert!(!m("DP").conflicts_with(&m("CN")));
    let mut dp = m("DP");
    assert!(dp.set_setting("max_depth", &SettingValue::Float(134.0)));
    assert!(dp.set_setting("show_approach_circles", &SettingValue::Bool(false)));
    assert_eq!(
        dp,
        Mod::Depth {
            max_depth: 130.0,
            show_approach_circles: false
        }
    );
    assert!(dp.set_setting("max_depth", &SettingValue::Float(900.0)));
    assert!(matches!(dp, Mod::Depth { max_depth, .. } if max_depth == 200.0));
    assert_eq!(
        dp.settings(),
        [
            ("max_depth".to_owned(), SettingValue::Float(200.0)),
            (
                "show_approach_circles".to_owned(),
                SettingValue::Bool(false)
            ),
        ]
    );
    let base = difficulty();
    let v2 = MultiplierContext {
        version: MultiplierVersion::V2,
        difficulty_without_mods: &base,
    };
    assert_eq!(m("DP").score_multiplier(&v2), 1.0);
}

#[test]
fn bloom() {
    let m = Mod::from_acronym;
    for b in ["FL", "NS", "TD"] {
        assert!(
            m("BM").conflicts_with(&m(b)) && m(b).conflicts_with(&m("BM")),
            "{b}"
        );
    }
    let mut bm = m("BM");
    assert!(bm.set_setting("max_size_combo_count", &SettingValue::Int(2)));
    assert!(bm.set_setting("max_cursor_size", &SettingValue::Float(7.3)));
    assert_eq!(
        bm,
        Mod::Bloom {
            max_size_combo_count: 5,
            max_cursor_size: 7.5
        }
    );
    assert_eq!(
        bm.settings(),
        [
            ("max_size_combo_count".to_owned(), SettingValue::Int(5)),
            ("max_cursor_size".to_owned(), SettingValue::Float(7.5)),
        ]
    );
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModTimeRamp.cs, ModWindUp.cs, ModWindDown.cs, ModAdaptiveSpeed.cs, ModRateAdjust.cs (IncompatibleMods)
// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV1.cs, OsuScoreMultiplierCalculatorV2.cs (Fun)
#[test]
fn wind_up_wind_down_and_adaptive_speed() {
    let m = Mod::from_acronym;
    for a in ["WU", "WD", "AS"] {
        for b in ["HT", "DC", "DT", "NC"] {
            assert!(
                m(a).conflicts_with(&m(b)) && m(b).conflicts_with(&m(a)),
                "{a} {b}"
            );
        }
        assert_eq!(m(a).mod_type(), ModType::Fun);
        assert_eq!(m(a).acronym(), a);
    }
    assert!(m("WU").conflicts_with(&m("WD")) && m("WD").conflicts_with(&m("AS")));
    // Adaptive Speed lists `ModAutoplay`, Cinema among them; the ramps do not.
    for b in ["AT", "CN"] {
        assert!(
            m("AS").conflicts_with(&m(b)) && m(b).conflicts_with(&m("AS")),
            "{b}"
        );
        assert!(!m("WU").conflicts_with(&m(b)), "{b}");
    }
    assert!(!m("WU").conflicts_with(&m("HR")) && !m("AS").conflicts_with(&m("HD")));

    let base = difficulty();
    let context = |version| MultiplierContext {
        version,
        difficulty_without_mods: &base,
    };
    let (v1, v2) = (
        context(MultiplierVersion::V1),
        context(MultiplierVersion::V2),
    );
    for a in ["WU", "WD", "AS"] {
        assert_eq!(m(a).score_multiplier(&v1), 0.5, "{a}");
    }
    assert_eq!(m("AS").score_multiplier(&v2), 0.1);
    // 0.8 of the slower end's multiplier and 0.2 of the faster's: Double Time's at 1 and
    // 1.5, Half Time's at 0.75.
    assert!((m("WU").score_multiplier(&v2) - (0.8 + 0.2 * 1.23)).abs() < 1e-9);
    assert!((m("WD").score_multiplier(&v2) - (0.8 * 0.55 + 0.2)).abs() < 1e-9);

    // The speed at the start, which the difficulty is rated at (`CalculateRateWithMods` asks
    // for the rate at time 0, before the first object), and the preview's final speed.
    let set = |a: &str| ModSet::new(vec![m(a)]).unwrap();
    assert_eq!(set("WU").true_gameplay_rate(), 1.0);
    assert_eq!(set("WU").preview_rate().rate, 1.5);
    assert_eq!(set("WD").preview_rate().frequency, 0.75);
    assert_eq!(set("AS").preview_rate().rate, 1.0);
    let mut wu = m("WU");
    assert!(wu.set_setting("initial_rate", &SettingValue::Float(0.8)));
    assert!(wu.set_setting("adjust_pitch", &SettingValue::Bool(false)));
    assert_eq!(
        wu.rate(),
        Some(RateChange {
            rate: 0.8,
            frequency: 1.0
        })
    );
    assert_eq!(
        wu.settings(),
        [
            ("initial_rate".to_owned(), SettingValue::Float(0.8)),
            ("adjust_pitch".to_owned(), SettingValue::Bool(false)),
        ]
    );
    // A score block brings the settings back.
    assert_eq!(Mod::from_api(&wu.to_api()), wu);
}
