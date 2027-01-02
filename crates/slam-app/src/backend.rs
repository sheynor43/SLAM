//! The render backend, chosen once at start (ADR-0024, ADR-0080, ADR-0104, ADR-0105):
//! OpenGL 3.3, and on Windows Direct3D 11 (ADR-0294); there each of the two stands in for
//! the other when that one cannot start. Scenes are generic over [`Backend`], so
//! a frame runs one backend's code without a `match` or dynamic dispatch.

use std::time::{Duration, Instant};

use slam_engine::gl::SdlGlSurface;
use slam_input::{InputWindow, PriorityOutcome, PriorityRequest};
use slam_render::gl::{GlDebug, GlDevice};
use slam_render::{Device, DeviceError, Extent, Limits};

use crate::failure::Failure;

fn display_failure(detail: String) -> Failure {
    Failure::known("error-display", &detail).with_detail(detail)
}

fn device_failure<B: Backend>(error: impl std::fmt::Display) -> Failure {
    display_failure(format!("{}: {error}", B::NAME))
}

/// Which backend to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Renderer {
    /// The platform's: on Windows Direct3D 11, with OpenGL when it cannot start (ADR-0294);
    /// elsewhere OpenGL 3.3.
    #[default]
    Auto,
    /// OpenGL 3.3 without the fallback (the command line).
    OpenGl,
    /// Direct3D 11 without the fallback (the command line): failing to make it is an
    /// error.
    D3d11,
    /// OpenGL 3.3, on Windows with Direct3D 11 when it cannot start (the settings,
    /// ADR-0105).
    PreferOpenGl,
}

impl Renderer {
    pub const NAMES: &str = "auto, opengl, d3d11";

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "opengl" => Some(Self::OpenGl),
            "d3d11" => Some(Self::D3d11),
            _ => None,
        }
    }
}

/// The kind of window a backend draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    /// [`InputWindow::new_opengl`] and its variants.
    OpenGl,
    /// A window without OpenGL, for a backend with its own swapchain
    /// ([`InputWindow::new_native_in`]).
    Native,
}

/// A backend's surface, made on the window thread, and the device it makes on the draw
/// thread (ADR-0018, ADR-0082).
pub trait Backend: Send + Sized + 'static {
    /// Its resources are `Send` too: scenes holding them are made on other threads,
    /// while the resources exist only on the draw thread.
    type Device: Device<Texture: Send, Buffer: Send, Pipeline: Send, RenderTarget: Send> + Send;

    /// For logs and reports.
    const NAME: &str;
    const WINDOW: WindowKind;

    /// Makes the surface of `window` (of [`Backend::WINDOW`]'s kind) on the window
    /// thread. A device is made on it right away, as the draw thread will make it
    /// (D3D11: hardware adapter, debug layer in debug builds), to fall back before the
    /// draw thread starts and to read its limits, and released again for the draw
    /// thread. A failure here is what `--renderer d3d11` reports.
    fn open(window: &mut InputWindow, priority: PriorityRequest) -> Result<Opened<Self>, Failure>;

    /// Makes the device on the draw thread.
    fn create_device(self) -> Result<Self::Device, DeviceError>;

    /// Releases the device on the draw thread. Returns the surface when the backend
    /// can make a device on it again (OpenGL hands its context back to be destroyed on
    /// the window thread); a D3D11 swapchain goes with the device.
    fn release(device: Self::Device) -> Result<Option<Self>, DeviceError>;

    /// Picks where the next frame goes while the startup intro is over the desktop
    /// (ADR-0256); `opaque`: the frame hides everything behind it. Returns whether it is
    /// drawn over the desktop, so that the desktop shows where it is see-through.
    fn cover(device: &mut Self::Device, opaque: bool, now_ns: u64) -> bool {
        let _ = (device, opaque, now_ns);
        false
    }

    /// The black the game ended in dissolves over the desktop, where the window's system can
    /// show that (ADR-0257). On the window thread, after the draw thread; waits it out.
    fn farewell(self, window: &mut InputWindow) {
        let _ = window;
    }

    /// Adapter and API version for reports. Allocates.
    fn driver_info(device: &Self::Device) -> String;

    /// Waits until the GPU has run the frame's commands (`bench --finish`).
    fn finish(device: &mut Self::Device);

    /// The frame drawn so far, `size` RGBA pixels top row first, before it is presented;
    /// `None` where the backend cannot read it back. For the tour's screens
    /// (`crate::tour`): stalls and allocates.
    fn read_frame(device: &mut Self::Device, size: Extent) -> Option<Vec<u8>> {
        let _ = (device, size);
        None
    }
}

/// What [`Backend::open`] made.
pub struct Opened<B> {
    pub surface: B,
    pub limits: Limits,
    /// The drawable size when the surface was made.
    pub size_in_pixels: (u32, u32),
    /// The GPU priority the surface was given (ADR-0075).
    pub priority: PriorityOutcome,
}

impl Backend for SdlGlSurface {
    type Device = GlDevice<SdlGlSurface>;

    const NAME: &str = "OpenGL 3.3";
    const WINDOW: WindowKind = WindowKind::OpenGl;

    fn open(window: &mut InputWindow, priority: PriorityRequest) -> Result<Opened<Self>, Failure> {
        let context = window
            .create_gl_context_with(priority)
            .map_err(device_failure::<Self>)?;
        let priority = context.priority().clone();
        let size_in_pixels = context.size_in_pixels();
        let device = GlDevice::new(SdlGlSurface(context), GlDebug::for_build())
            .map_err(device_failure::<Self>)?;
        let limits = device.limits();
        let mut surface = device.into_surface().map_err(device_failure::<Self>)?;
        hand_off(&mut surface)?;
        Ok(Opened {
            surface,
            limits,
            size_in_pixels,
            priority,
        })
    }

    fn create_device(self) -> Result<Self::Device, DeviceError> {
        GlDevice::new(self, GlDebug::for_build())
    }

    fn release(device: Self::Device) -> Result<Option<Self>, DeviceError> {
        device.into_surface().map(Some)
    }

    fn farewell(self, window: &mut InputWindow) {
        if let Err(e) = dissolve(self, window) {
            tracing::warn!("exit: the black does not dissolve: {e}");
        }
        // Whatever happened, nothing stays over the desktop.
        window.end_farewell();
    }

    fn cover(device: &mut Self::Device, opaque: bool, now_ns: u64) -> bool {
        device.surface_mut().0.cover(opaque, now_ns)
    }

    fn driver_info(device: &Self::Device) -> String {
        device.driver_info()
    }

    fn finish(device: &mut Self::Device) {
        device.finish();
    }

    fn read_frame(device: &mut Self::Device, size: Extent) -> Option<Vec<u8>> {
        Some(device.read_frame(size))
    }
}

/// The window goes behind the black this long after the black has come, before it starts to
/// dissolve: compositors animate a window closing.
const FAREWELL_HOLD: Duration = Duration::from_millis(250);
/// How long the black dissolves.
const FAREWELL_FADE: Duration = Duration::from_millis(500);

fn dissolve(mut surface: SdlGlSurface, window: &mut InputWindow) -> Result<(), DeviceError> {
    if !window.cover_for_farewell(&mut surface.0) {
        return Ok(());
    }
    let mut device = GlDevice::new(surface, GlDebug::for_build())?;
    let mut frame = |window: &mut InputWindow, black: f32| {
        window.pump_events();
        device.begin_frame(slam_render::Color {
            a: black,
            ..slam_render::Color::BLACK
        });
        let shown = device.present();
        std::thread::sleep(Duration::from_millis(4));
        shown
    };
    // The window must not go before the black is there: a few frames until it is shown.
    for _ in 0..8 {
        frame(window, 1.0)?;
    }
    window.hide();
    let from = Instant::now() + FAREWELL_HOLD;
    loop {
        let gone = Instant::now().saturating_duration_since(from).as_secs_f32()
            / FAREWELL_FADE.as_secs_f32();
        // The same curve as the start's fade out of black.
        frame(window, slam_ui::intro::fade_in_black(gone))?;
        if gone >= 1.0 {
            break;
        }
    }
    device.into_surface().map(drop)
}

/// Makes the context current on another thread and releases it there, as the draw
/// thread will (ADR-0105): on Windows `wglMakeCurrent` has failed there although the
/// window thread made the context current, and that failure can still fall back.
fn hand_off(surface: &mut SdlGlSurface) -> Result<(), Failure> {
    let context = &mut surface.0;
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("slam-gl-handoff".into())
            .spawn_scoped(scope, || {
                context.make_current()?;
                context.release_current()
            })
            .map_err(|e| handoff_failure(Some(e.to_string())))?
            .join()
            .map_err(|_| handoff_failure(None))?
            .map_err(|e| handoff_failure(Some(e)))
    })
}

fn handoff_failure(reason: Option<String>) -> Failure {
    let diagnostic = format!(
        "{}: handing the GL context to another thread: {}",
        SdlGlSurface::NAME,
        reason.as_deref().unwrap_or("the thread panicked")
    );
    match reason {
        Some(detail) => Failure::known("error-gl-handoff", diagnostic).with_detail(detail),
        None => Failure::known("error-gl-handoff-panic", diagnostic),
    }
}

#[cfg(windows)]
mod d3d11 {
    use slam_engine::d3d11::SdlNativeWindow;
    use slam_input::{InputWindow, PriorityOutcome, PriorityRequest};
    use slam_render::d3d11::{D3d11Adapter, D3d11Debug, D3d11Device, SwapchainSurface};
    use slam_render::{Device, DeviceError, Extent};

    use super::{Backend, Failure, Opened, WindowKind, device_failure};

    fn create(
        window: SdlNativeWindow,
    ) -> Result<<SdlNativeWindow as Backend>::Device, DeviceError> {
        D3d11Device::new(D3d11Adapter::Hardware, D3d11Debug::for_build(), |device| {
            SwapchainSurface::new(device, window)
        })
    }

    impl Backend for SdlNativeWindow {
        type Device = D3d11Device<SwapchainSurface<SdlNativeWindow>>;

        const NAME: &str = "Direct3D 11";
        const WINDOW: WindowKind = WindowKind::Native;

        fn open(window: &mut InputWindow, _: PriorityRequest) -> Result<Opened<Self>, Failure> {
            let handle = window.native_handle().map_err(device_failure::<Self>)?;
            let size_in_pixels = handle.size_in_pixels();
            let device = create(SdlNativeWindow(handle)).map_err(device_failure::<Self>)?;
            let limits = device.limits();
            // Releases the swapchain and its handle (`Drop` flushes the release), so the
            // draw thread can make its own on the window.
            drop(device);
            let handle = window.native_handle().map_err(device_failure::<Self>)?;
            Ok(Opened {
                surface: SdlNativeWindow(handle),
                limits,
                size_in_pixels,
                // GPU priority is only asked of EGL contexts (ADR-0075).
                priority: PriorityOutcome::Unsupported,
            })
        }

        fn create_device(self) -> Result<Self::Device, DeviceError> {
            create(self)
        }

        fn release(device: Self::Device) -> Result<Option<Self>, DeviceError> {
            drop(device);
            Ok(None)
        }

        fn driver_info(device: &Self::Device) -> String {
            device.driver_info()
        }

        fn finish(device: &mut Self::Device) {
            device.finish();
        }

        /// The swapchain's back buffer read through a staging texture (ADR-0206). A failed
        /// read is an empty image, not `None`: the renderer can read frames, this one just
        /// failed, and the screenshot reports a failure (its size does not match).
        fn read_frame(device: &mut Self::Device, _: Extent) -> Option<Vec<u8>> {
            let read = device
                .surface()
                .back_buffer()
                .ok_or_else(|| "no back buffer".to_owned())
                .and_then(|texture| device.read_texture(&texture).map_err(|e| e.to_string()));
            Some(read.unwrap_or_else(|e| {
                tracing::warn!("reading the frame back failed: {e}");
                Vec::new()
            }))
        }
    }
}

/// Code to run with the chosen backend, monomorphised for it.
pub trait WithBackend {
    type Output;

    fn run<B: Backend>(self, window: InputWindow, opened: Opened<B>) -> Self::Output;
}

/// Opens a window with `window` and its surface for the backend `renderer` picks, and
/// runs `then` with them. On Windows, with [`Renderer::Auto`] a failure to start Direct3D 11
/// is logged and its window closed before OpenGL's opens; with
/// [`Renderer::PreferOpenGl`] the other way round.
pub fn run<W: WithBackend>(
    renderer: Renderer,
    priority: PriorityRequest,
    window: impl Fn(WindowKind) -> Result<InputWindow, String>,
    then: W,
) -> Result<W::Output, String> {
    run_for_ui(renderer, priority, window, then).map_err(|e| e.to_string())
}

/// Preserve structured startup failures for the game and installer.
pub(crate) fn run_for_ui<W: WithBackend>(
    renderer: Renderer,
    priority: PriorityRequest,
    window: impl Fn(WindowKind) -> Result<InputWindow, String>,
    then: W,
) -> Result<W::Output, Failure> {
    #[cfg(windows)]
    let d3d11 = || open::<slam_engine::d3d11::SdlNativeWindow>(&window, priority);
    #[cfg(not(windows))]
    let d3d11 = || -> Result<(InputWindow, Opened<SdlGlSurface>), Failure> {
        Err(display_failure(
            "Direct3D 11 is only available on Windows".into(),
        ))
    };
    let opened = choose(renderer, cfg!(windows), d3d11, || {
        open::<SdlGlSurface>(&window, priority)
    })?;
    Ok(match opened {
        Chosen::D3d11((window, opened)) => then.run(window, opened),
        Chosen::OpenGl((window, opened)) => then.run(window, opened),
    })
}

fn open<B: Backend>(
    window: &impl Fn(WindowKind) -> Result<InputWindow, String>,
    priority: PriorityRequest,
) -> Result<(InputWindow, Opened<B>), Failure> {
    let mut window = window(B::WINDOW).map_err(display_failure)?;
    let opened = B::open(&mut window, priority)?;
    tracing::info!("render backend: {}", B::NAME);
    Ok((window, opened))
}

/// Which backend was opened.
#[derive(Debug, PartialEq, Eq)]
enum Chosen<D, G> {
    D3d11(D),
    OpenGl(G),
}

/// Opens the backend `renderer` asks for. `has_d3d11`: the platform has Direct3D 11,
/// which [`Renderer::Auto`] tries first and [`Renderer::PreferOpenGl`] falls back to.
fn choose<D, G, E: std::fmt::Display>(
    renderer: Renderer,
    has_d3d11: bool,
    d3d11: impl FnOnce() -> Result<D, E>,
    opengl: impl FnOnce() -> Result<G, E>,
) -> Result<Chosen<D, G>, E> {
    match renderer {
        Renderer::OpenGl => opengl().map(Chosen::OpenGl),
        Renderer::D3d11 => d3d11().map(Chosen::D3d11),
        Renderer::Auto | Renderer::PreferOpenGl if !has_d3d11 => opengl().map(Chosen::OpenGl),
        Renderer::PreferOpenGl => match opengl() {
            Ok(opengl) => Ok(Chosen::OpenGl(opengl)),
            Err(e) => {
                tracing::warn!("{e}; falling back to Direct3D 11");
                d3d11().map(Chosen::D3d11)
            }
        },
        Renderer::Auto => match d3d11() {
            Ok(d3d11) => Ok(Chosen::D3d11(d3d11)),
            Err(e) => {
                tracing::warn!("{e}; falling back to OpenGL 3.3");
                opengl().map(Chosen::OpenGl)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn ok(calls: &Cell<u32>) -> impl FnOnce() -> Result<u32, String> + '_ {
        move || {
            calls.set(calls.get() + 1);
            Ok(calls.get())
        }
    }

    fn failing() -> Result<u32, String> {
        Err("no context".into())
    }

    #[test]
    fn gl_handoff_translates_the_operation_and_keeps_the_driver_detail() {
        let loc = slam_ui::i18n::Localizer::builtin().unwrap();
        loc.set_language("zh-CN").unwrap();
        let failed = handoff_failure(Some("WGL 123".into()));
        assert_eq!(
            failed.render(&loc),
            "无法将 OpenGL 上下文移交给另一线程。 WGL 123"
        );
        assert!(failed.to_string().contains("handing the GL context"));
        let panic = handoff_failure(None);
        assert_eq!(panic.render(&loc), "移交 OpenGL 上下文时，线程异常退出。");
        assert!(panic.to_string().contains("the thread panicked"));
    }

    #[test]
    fn prefer_opengl_opens_opengl() {
        for has_d3d11 in [true, false] {
            let (d, g) = (Cell::new(0), Cell::new(0));
            assert_eq!(
                choose(Renderer::PreferOpenGl, has_d3d11, ok(&d), ok(&g)),
                Ok(Chosen::OpenGl(1))
            );
            assert_eq!(d.get(), 0);
        }
    }

    #[test]
    fn prefer_opengl_falls_back_to_d3d11_when_opengl_fails() {
        let d = Cell::new(0);
        assert_eq!(
            choose(Renderer::PreferOpenGl, true, ok(&d), failing),
            Ok(Chosen::D3d11(1))
        );
    }

    #[test]
    fn prefer_opengl_reports_the_d3d11_failure_when_both_fail() {
        let d3d11 = || -> Result<u32, String> { Err("no swapchain".into()) };
        assert_eq!(
            choose(Renderer::PreferOpenGl, true, d3d11, failing),
            Err::<Chosen<u32, u32>, _>("no swapchain".into())
        );
    }

    #[test]
    fn prefer_opengl_without_d3d11_reports_the_opengl_failure() {
        let d = Cell::new(0);
        assert_eq!(
            choose(Renderer::PreferOpenGl, false, ok(&d), failing),
            Err::<Chosen<u32, u32>, _>("no context".into())
        );
        assert_eq!(d.get(), 0);
    }

    #[test]
    fn auto_opens_d3d11_where_there_is_one() {
        let (d, g) = (Cell::new(0), Cell::new(0));
        assert_eq!(
            choose(Renderer::Auto, true, ok(&d), ok(&g)),
            Ok(Chosen::D3d11(1))
        );
        assert_eq!(g.get(), 0);
    }

    #[test]
    fn auto_falls_back_to_opengl_when_d3d11_fails() {
        let g = Cell::new(0);
        assert_eq!(
            choose(Renderer::Auto, true, failing, ok(&g)),
            Ok(Chosen::OpenGl(1))
        );
    }

    #[test]
    fn auto_uses_opengl_without_d3d11() {
        let (d, g) = (Cell::new(0), Cell::new(0));
        assert_eq!(
            choose(Renderer::Auto, false, ok(&d), ok(&g)),
            Ok(Chosen::OpenGl(1))
        );
        assert_eq!(d.get(), 0);
    }

    #[test]
    fn an_explicit_backend_does_not_fall_back() {
        let (d, g) = (Cell::new(0), Cell::new(0));
        assert_eq!(
            choose(Renderer::D3d11, true, failing, ok(&g)),
            Err::<Chosen<u32, u32>, _>("no context".into())
        );
        assert_eq!(
            choose(Renderer::OpenGl, true, ok(&d), failing),
            Err::<Chosen<u32, u32>, _>("no context".into())
        );
        assert_eq!((d.get(), g.get()), (0, 0));
    }

    #[test]
    fn renderer_names_parse() {
        assert_eq!(Renderer::parse("auto"), Some(Renderer::Auto));
        assert_eq!(Renderer::parse("opengl"), Some(Renderer::OpenGl));
        assert_eq!(Renderer::parse("d3d11"), Some(Renderer::D3d11));
        assert_eq!(Renderer::parse("vulkan"), None);
    }
}
