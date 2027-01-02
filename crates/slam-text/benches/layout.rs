//! Time to lay out a short text that changes every frame, as the HUD's counters do.
//!
//! Run: `cargo bench -p slam-text --bench layout`. Not built for Windows targets (no
//! criterion there, see `Cargo.toml`).

#[cfg(windows)]
fn main() {}

#[cfg(not(windows))]
mod bench {
    use criterion::{Criterion, criterion_group};
    use slam_text::{FontRegistry, Layout, LayoutContext, MICHROMA_FAMILY, TextStyle, UI_FAMILY};

    fn bench(c: &mut Criterion) {
        let registry = FontRegistry::with_builtin();
        let mut group = c.benchmark_group("layout");
        for (name, family, text) in [
            ("ui_number", UI_FAMILY, "1234567"),
            ("hud_number", MICHROMA_FAMILY, "1234567"),
            ("ui_cyrillic", UI_FAMILY, "Пропустить"),
            ("ui_chinese", UI_FAMILY, "准确率 98.76%"),
        ] {
            let style = TextStyle::new(registry.family(family).unwrap(), 400, 20.0);
            let mut context = LayoutContext::new();
            let mut out = Layout::new();
            group.bench_function(name, |b| {
                b.iter(|| {
                    context.layout_into(&registry, std::hint::black_box(text), &style, &mut out);
                    std::hint::black_box(out.glyphs().len())
                });
            });
        }
        group.finish();
    }

    criterion_group!(benches, bench);
}

// What `criterion_main!` expands to; the macro cannot sit inside the module.
#[cfg(not(windows))]
fn main() {
    bench::benches();
    criterion::Criterion::default()
        .configure_from_args()
        .final_summary();
}
