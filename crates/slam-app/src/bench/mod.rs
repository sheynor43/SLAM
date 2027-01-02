//! Benchmark scene: an empty frame plus moving sprites, drawn for a fixed time, then
//! a report of frame rate, frame-time percentiles, limiter lateness and draw calls.
//! Developer tool: its console output is not localised.

mod record;
mod scene;
mod thread;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use slam_engine::clock::now_ns;
use slam_engine::limiter::{LimiterMode, MAX_HZ};
use slam_engine::{Engine, EngineConfig, EngineCounters, TickInfo, Update};
use slam_input::{InputEvent, InputWindow, PriorityRequest, TickMapper, event_ring, sdl_ticks_ns};

pub use record::{FrameWork, MAX_RECORDED_FPS, Percentiles, Recorder, Report, Stalls};
pub(crate) use scene::QuitOnDrop;
pub use scene::{Scene, fill};
pub use thread::ThreadSched;

use crate::backend::{self, Backend, Opened, Renderer, WindowKind, WithBackend};
use crate::settings::DrawRate;

/// Longest measurement or warm-up accepted: buffers for the whole window are
/// allocated up front (24 bytes per frame at [`MAX_RECORDED_FPS`]).
pub const MAX_SECONDS: f64 = 300.0;

pub const USAGE: &str = "usage: slam-app bench [--seconds S] [--warmup S] [--sprites N] \
                         [--hz HZ (0 = unlimited)] [--sync] [--vrr] [--spin-us US] [--fullscreen] [--finish] \
                         [--renderer auto|opengl|d3d11] \
                         [--no-gpu-priority] [--cpu N] [--fifo PRIO] [--nice N] [--stall-us US] [--dump FILE.csv]";

/// Benchmark settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Length of the measurement window.
    pub seconds: f64,
    /// Time from start that is not measured: GL setup, driver warm-up.
    pub warmup: f64,
    pub sprites: usize,
    /// Draw rate limit; `None` draws as fast as possible.
    pub hz: Option<f64>,
    /// Vertical sync: the display paces an unlimited rate.
    pub sync: bool,
    /// The VRR mode of the settings on the window's display, in place of `hz` and `sync`
    /// (ADR-0322).
    pub vrr: bool,
    /// Limiter busy-wait threshold; `None` keeps the engine default.
    pub spin_us: Option<u64>,
    /// Borderless desktop fullscreen instead of a 1280×720 window.
    pub fullscreen: bool,
    /// Wait for the GPU (`glFinish`) before `present`, to tell GPU waits from the swap
    /// itself.
    pub finish: bool,
    /// The render backend, to compare them on one machine (#271).
    pub renderer: Renderer,
    /// Default GPU priority instead of high, for comparisons (ADR-0075).
    pub no_gpu_priority: bool,
    /// Scheduling of the draw thread.
    pub sched: ThreadSched,
    /// Frames whose work takes longer count as stalls in the report.
    pub stall_us: u32,
    /// Where to write per-frame samples as CSV.
    pub dump: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            seconds: 10.0,
            warmup: 1.0,
            sprites: 500,
            hz: None,
            sync: false,
            vrr: false,
            spin_us: None,
            fullscreen: false,
            finish: false,
            renderer: Renderer::Auto,
            no_gpu_priority: false,
            sched: ThreadSched::default(),
            stall_us: 500,
            dump: None,
        }
    }
}

impl Options {
    /// The limiter mode on a display of `refresh_hz`, 0 when not known.
    fn draw(&self, refresh_hz: f64) -> LimiterMode {
        match (self.vrr, self.sync, self.hz) {
            (true, ..) => DrawRate::Vrr.to_limiter(refresh_hz),
            (_, true, hz) => LimiterMode::Synced(hz.unwrap_or(MAX_HZ)),
            (_, _, Some(hz)) => LimiterMode::Hz(hz),
            _ => LimiterMode::Unlimited,
        }
    }

    /// Parses the arguments after `bench`.
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(flag) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
            match flag.as_str() {
                "--seconds" => options.seconds = number(&flag, &value()?)?,
                "--warmup" => options.warmup = number(&flag, &value()?)?,
                "--sprites" => options.sprites = number(&flag, &value()?)?,
                "--hz" => {
                    let hz: f64 = number(&flag, &value()?)?;
                    options.hz = (hz != 0.0).then_some(hz);
                }
                "--sync" => options.sync = true,
                "--vrr" => options.vrr = true,
                "--spin-us" => options.spin_us = Some(number(&flag, &value()?)?),
                "--fullscreen" => options.fullscreen = true,
                "--finish" => options.finish = true,
                "--renderer" => {
                    let name = value()?;
                    options.renderer = Renderer::parse(&name).ok_or_else(|| {
                        format!("--renderer: {name} is not one of {}", Renderer::NAMES)
                    })?;
                }
                "--no-gpu-priority" => options.no_gpu_priority = true,
                "--cpu" => options.sched.cpu = Some(number(&flag, &value()?)?),
                "--fifo" => {
                    let priority = number(&flag, &value()?)?;
                    if !(1..=99).contains(&priority) {
                        return Err(format!("--fifo must be in [1, 99], got {priority}"));
                    }
                    options.sched.fifo = Some(priority);
                }
                "--nice" => {
                    let nice = number(&flag, &value()?)?;
                    if !(-20..=19).contains(&nice) {
                        return Err(format!("--nice must be in [-20, 19], got {nice}"));
                    }
                    options.sched.nice = Some(nice);
                }
                "--stall-us" => options.stall_us = number(&flag, &value()?)?,
                "--dump" => options.dump = Some(PathBuf::from(value()?)),
                _ => return Err(format!("unknown argument {flag}")),
            }
        }
        let valid = |x: f64| (0.0..=MAX_SECONDS).contains(&x);
        if options.stall_us > u32::MAX / 1000 {
            return Err(format!("--stall-us must be at most {}", u32::MAX / 1000));
        }
        if !valid(options.seconds) || options.seconds == 0.0 || !valid(options.warmup) {
            return Err(format!(
                "--seconds must be in (0, {MAX_SECONDS}] and --warmup in [0, {MAX_SECONDS}]"
            ));
        }
        Ok(options)
    }
}

pub(crate) fn number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("{flag}: invalid value {value}"))
}

struct Idle;

impl Update for Idle {
    type Snapshot = ();

    fn tick(&mut self, _: &TickInfo, _: &[InputEvent], _: &mut ()) {}
}

/// Runs the benchmark in a window and prints the report.
pub fn run(options: &Options) -> Result<(), String> {
    let request = if options.no_gpu_priority {
        PriorityRequest::Default
    } else {
        PriorityRequest::High
    };
    let window = |kind| {
        let (title, width, height) = ("SLAM benchmark", 1280, 720);
        let mut window = match kind {
            WindowKind::OpenGl => InputWindow::new_opengl(title, width, height),
            WindowKind::Native => InputWindow::new(title, width, height),
        }
        .map_err(|e| e.to_string())?;
        if options.fullscreen {
            window.set_fullscreen(true).map_err(|e| e.to_string())?;
        }
        Ok(window)
    };
    backend::run(options.renderer, request, window, Bench(options))?
}

struct Bench<'a>(&'a Options);

impl WithBackend for Bench<'_> {
    type Output = Result<(), String>;

    fn run<B: Backend>(self, window: InputWindow, opened: Opened<B>) -> Self::Output {
        measure(self.0, window, opened)
    }
}

fn measure<B: Backend>(
    options: &Options,
    mut window: InputWindow,
    opened: Opened<B>,
) -> Result<(), String> {
    let Opened {
        surface, priority, ..
    } = opened;

    let epoch_ns = now_ns();
    let to_ns = |s: f64| (s * 1e9) as u64;
    let start_ns = epoch_ns + to_ns(options.warmup);
    let end_ns = start_ns + to_ns(options.seconds);
    let recorder = Recorder::new(start_ns, end_ns, Recorder::capacity_for(options.seconds));

    let refresh = window.window_refresh();
    let mut config = EngineConfig {
        draw: options.draw(refresh.hz()),
        ..EngineConfig::default()
    };
    if let Some(spin_us) = options.spin_us {
        config.spin_threshold_ns = spin_us.saturating_mul(1000);
        config.draw_spin = slam_engine::limiter::Spin::Fixed(config.spin_threshold_ns);
    }
    let counters = Arc::new(EngineCounters::default());
    let (mut sink, source) = event_ring(1024);
    let engine = Engine::spawn_with_counters(
        config,
        Idle,
        Scene::new(
            surface,
            options.sprites,
            epoch_ns,
            recorder,
            window.quit_handle(),
            options.finish,
            options.sched,
        ),
        (),
        source,
        counters,
    )
    .map_err(|e| e.to_string())?;
    sink.set_notify(engine.waker().as_notify());

    // Close the window shortly after the window ends; closing it earlier stops the
    // benchmark early.
    let quit = window.quit_handle();
    let follow = options.vrr.then(|| (options.clone(), refresh.clone()));
    let draw_rate = engine.draw_rate().clone();
    let timer = std::thread::spawn(move || {
        let until = end_ns + 100_000_000;
        // The system may put the window on another display after it opened.
        while let Some((options, refresh)) = &follow
            && now_ns() < until
        {
            let wanted = options.draw(refresh.hz());
            if wanted != draw_rate.mode() {
                // Within the limiter's range by its formula.
                let _ = draw_rate.set_mode(wanted);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_nanos(until.saturating_sub(now_ns())));
        quit.request();
    });

    let mut mapper = TickMapper::new(now_ns, sdl_ticks_ns);
    let ran = window.run(&mut sink, &mut mapper);

    // Stop drawing and release the surface before the window.
    let mut stopped = engine.shutdown();
    let scene = &mut stopped.draw;
    let dumped = options.dump.as_ref().map(|path| {
        std::fs::File::create(path)
            .and_then(|file| scene.recorder.write_csv(std::io::BufWriter::new(file)))
            .map_err(|e| format!("--dump {}: {e}", path.display()))
    });
    let report = scene.recorder.report(options.stall_us.saturating_mul(1000));
    let sprites = options.sprites;
    let refresh_hz = refresh.hz();
    let mode = match options.draw(refresh_hz) {
        LimiterMode::Unlimited => "unlimited".to_owned(),
        LimiterMode::Hz(hz) => format!("{hz} Hz"),
        LimiterMode::Synced(hz) => format!("{hz:.2} Hz with vertical sync"),
    };
    println!("display: {refresh_hz:.2} Hz");
    if cfg!(debug_assertions) {
        println!("warning: debug build with GPU debug output, numbers are not representative");
    }
    println!(
        "renderer: {}, driver: {}, video: {}",
        B::NAME,
        scene.driver,
        window.video_driver()
    );
    println!("gpu priority: {priority:?}");
    let fullscreen = if options.fullscreen {
        "fullscreen"
    } else {
        "windowed"
    };
    let finish = if options.finish {
        ", GPU finish before present"
    } else {
        ""
    };
    println!("{fullscreen}{finish}, draw thread {:?}", options.sched);
    if let Err(e) = &scene.sched_result {
        println!("warning: draw thread scheduling failed: {e}");
    }
    println!(
        "{sprites} sprites, draw {mode}, {} s after {} s warm-up",
        options.seconds, options.warmup
    );
    print!("{report}");
    drop(stopped);
    drop(window);
    // The timer may still be sleeping if the window was closed early.
    drop(timer);
    ran.map_err(|e| e.to_string())?;
    dumped.transpose().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn the_sync_flags_pick_the_limiter_mode() {
        let draw = |args: &[&str]| {
            Options::parse(args.iter().map(|a| (*a).to_owned()))
                .unwrap()
                .draw(180.0)
        };
        assert_eq!(draw(&[]), LimiterMode::Unlimited);
        assert_eq!(draw(&["--sync"]), LimiterMode::Synced(MAX_HZ));
        assert_eq!(draw(&["--sync", "--hz", "60"]), LimiterMode::Synced(60.0));
        let LimiterMode::Synced(hz) = draw(&["--vrr", "--hz", "60"]) else {
            panic!("VRR is synced");
        };
        assert!((hz - 177.3).abs() < 1e-9);
    }

    #[test]
    fn defaults() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(Options::default().sprites, 500);
    }

    #[test]
    fn flags() {
        let o = parse(&[
            "--seconds",
            "5",
            "--warmup",
            "0",
            "--sprites",
            "0",
            "--hz",
            "4000",
            "--spin-us",
            "50",
        ])
        .unwrap();
        assert_eq!(
            o,
            Options {
                seconds: 5.0,
                warmup: 0.0,
                sprites: 0,
                hz: Some(4000.0),
                spin_us: Some(50),
                ..Options::default()
            }
        );
        let o = parse(&[
            "--fullscreen",
            "--finish",
            "--renderer",
            "opengl",
            "--no-gpu-priority",
            "--cpu",
            "3",
            "--fifo",
            "10",
            "--nice",
            "-5",
            "--stall-us",
            "300",
            "--dump",
            "frames.csv",
        ])
        .unwrap();
        assert!(o.fullscreen && o.finish && o.no_gpu_priority);
        assert_eq!(o.renderer, Renderer::OpenGl);
        assert_eq!(
            o.sched,
            ThreadSched {
                cpu: Some(3),
                fifo: Some(10),
                nice: Some(-5),
            }
        );
        assert_eq!(o.stall_us, 300);
        assert_eq!(o.dump, Some(PathBuf::from("frames.csv")));
        assert_eq!(parse(&["--hz", "0"]).unwrap().hz, None);
    }

    #[test]
    fn errors() {
        assert!(parse(&["--sprites"]).is_err());
        assert!(parse(&["--sprites", "-1"]).is_err());
        assert!(parse(&["--seconds", "0"]).is_err());
        assert!(parse(&["--seconds", "inf"]).is_err());
        assert!(parse(&["--seconds", "NaN"]).is_err());
        assert!(parse(&["--seconds", "301"]).is_err());
        assert!(parse(&["--warmup", "1e12"]).is_err());
        assert!(parse(&["--warmup", "-1"]).is_err());
        assert!(parse(&["--frobnicate"]).is_err());
        assert!(parse(&["--fifo", "0"]).is_err());
        assert!(parse(&["--fifo", "100"]).is_err());
        assert!(parse(&["--nice", "20"]).is_err());
        assert!(parse(&["--cpu", "-1"]).is_err());
        assert!(parse(&["--stall-us", "5000000"]).is_err());
        assert!(parse(&["--dump"]).is_err());
        assert!(parse(&["--renderer", "vulkan"]).is_err());
    }
}
