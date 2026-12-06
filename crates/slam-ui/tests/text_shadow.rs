//! Light text and icons are drawn twice, a shadow pass then the text; dark ink once
//! (ADR-0210).

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_render::sprite::SpriteBatch;
use slam_render::textures::Textures;
use slam_render::{
    BufferDesc, Color, DescError, Device, DeviceError, DrawError, Extent, IndexFormat, Limits,
    Origin, PipelineDesc, RenderTargetDesc, TextureDesc,
};
use slam_text::{
    FontRegistry, GlyphAtlasConfig, GlyphCache, Icon, Layout, LayoutContext, TextStyle, UI_FAMILY,
    glyph_atlas,
};
use slam_ui::text::{push_icon, push_text};
use slam_ui::theme::Theme;

/// Takes texture uploads, so that glyphs get ready; nothing else is reached.
#[derive(Default)]
struct UploadDevice {
    next: u32,
}

impl Device for UploadDevice {
    type Texture = u32;
    type Buffer = ();
    type Pipeline = ();
    type RenderTarget = ();

    fn limits(&self) -> Limits {
        LIMITS
    }
    fn create_texture(&mut self, _: &TextureDesc, _: Option<&[u8]>) -> Result<u32, DeviceError> {
        self.next += 1;
        Ok(self.next)
    }
    fn destroy_texture(&mut self, _: u32) {}
    fn write_texture(&mut self, _: &u32, _: Origin, _: Extent, _: &[u8]) -> Result<(), DescError> {
        Ok(())
    }
    fn create_buffer(&mut self, _: &BufferDesc, _: Option<&[u8]>) -> Result<(), DeviceError> {
        unimplemented!()
    }
    fn destroy_buffer(&mut self, _: ()) {
        unimplemented!()
    }
    fn write_buffer(&mut self, _: &(), _: u64, _: &[u8]) -> Result<(), DescError> {
        unimplemented!()
    }
    fn create_pipeline(&mut self, _: &PipelineDesc<'_>) -> Result<(), DeviceError> {
        unimplemented!()
    }
    fn destroy_pipeline(&mut self, _: ()) {
        unimplemented!()
    }
    fn create_render_target(&mut self, _: &RenderTargetDesc) -> Result<(), DeviceError> {
        unimplemented!()
    }
    fn destroy_render_target(&mut self, _: ()) {
        unimplemented!()
    }
    fn render_target_texture<'a>(&self, _: &'a ()) -> &'a u32 {
        unimplemented!()
    }
    fn begin_frame(&mut self, _: Color) -> Extent {
        unimplemented!()
    }
    fn begin_pass(&mut self, _: Option<&()>, _: Option<Color>) -> Extent {
        unimplemented!()
    }
    fn set_pipeline(&mut self, _: &()) {
        unimplemented!()
    }
    fn set_vertex_buffer(&mut self, _: &(), _: u64) -> Result<(), DrawError> {
        unimplemented!()
    }
    fn set_index_buffer(&mut self, _: &(), _: IndexFormat) -> Result<(), DrawError> {
        unimplemented!()
    }
    fn set_uniform_buffer(&mut self, _: u32, _: &()) -> Result<(), DrawError> {
        unimplemented!()
    }
    fn set_texture(&mut self, _: u32, _: &u32) -> Result<(), DrawError> {
        unimplemented!()
    }
    fn draw(&mut self, _: Range<u32>) -> Result<(), DrawError> {
        unimplemented!()
    }
    fn draw_indexed(&mut self, _: Range<u32>) -> Result<(), DrawError> {
        unimplemented!()
    }
    fn present(&mut self) -> Result<(), DeviceError> {
        unimplemented!()
    }
}

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 12,
    max_texture_slots: 16,
};

struct Rig {
    glyphs: GlyphCache,
    layout: Layout,
    batch: SpriteBatch,
}

/// A rig whose glyphs for "Hello" and the icon are ready.
fn rig(theme: &Theme) -> Rig {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let family = registry.family(UI_FAMILY).unwrap();
    let layout =
        LayoutContext::new().layout(&registry, "Hello", &TextStyle::new(family, 400, 20.0));
    let (mut device, mut textures) = (UploadDevice::default(), Textures::with_capacity(16));
    let mut batch = SpriteBatch::with_capacity(64);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        batch.clear();
        let text = push_text(
            &mut batch,
            &layout,
            [0.0; 2],
            Color::BLACK,
            &mut glyphs,
            theme,
        );
        let icon = push_icon(
            &mut batch,
            &mut glyphs,
            Icon::Gear,
            [0.0; 2],
            24.0,
            Color::BLACK,
            theme,
        );
        if text.pending == 0 && icon.pending == 0 {
            break;
        }
        glyphs.process(&mut device, &mut textures);
        assert!(Instant::now() < deadline, "glyphs did not get ready");
        std::thread::sleep(Duration::from_millis(1));
    }
    Rig {
        glyphs,
        layout,
        batch,
    }
}

#[test]
fn light_text_is_recorded_twice_and_dark_text_once() {
    let theme = Theme::default();
    let mut rig = rig(&theme);
    rig.batch.clear();
    let stats = push_text(
        &mut rig.batch,
        &rig.layout,
        [5.0, 5.0],
        Color::BLACK,
        &mut rig.glyphs,
        &theme,
    );
    let glyphs = stats.drawn as usize;
    assert_eq!(glyphs, 5);
    assert_eq!(rig.batch.len(), glyphs, "dark ink: no shadow");
    rig.batch.clear();
    push_text(
        &mut rig.batch,
        &rig.layout,
        [5.0, 5.0],
        Color::WHITE,
        &mut rig.glyphs,
        &theme,
    );
    assert_eq!(rig.batch.len(), 2 * glyphs, "light ink: shadow and text");
    // The shadow pass comes first: black, dropped below the text.
    let shadow = &rig.batch.vertices()[0];
    let ink = &rig.batch.vertices()[glyphs * 4];
    assert_eq!(shadow.colour[..3], [0.0, 0.0, 0.0]);
    assert_eq!(ink.colour, [1.0, 1.0, 1.0, 1.0]);
    assert!(shadow.position[1] > ink.position[1]);
    assert_eq!(shadow.position[0], ink.position[0]);
    // Shadows off: one pass.
    rig.batch.clear();
    let flat = theme.with_shadow(0.0);
    push_text(
        &mut rig.batch,
        &rig.layout,
        [5.0, 5.0],
        Color::WHITE,
        &mut rig.glyphs,
        &flat,
    );
    assert_eq!(rig.batch.len(), glyphs);
}

#[test]
fn light_icons_have_a_shadow_too() {
    let theme = Theme::default();
    let mut rig = rig(&theme);
    rig.batch.clear();
    push_icon(
        &mut rig.batch,
        &mut rig.glyphs,
        Icon::Gear,
        [0.0; 2],
        24.0,
        Color::WHITE,
        &theme,
    );
    assert_eq!(rig.batch.len(), 2);
    rig.batch.clear();
    push_icon(
        &mut rig.batch,
        &mut rig.glyphs,
        Icon::Gear,
        [0.0; 2],
        24.0,
        Color::BLACK,
        &theme,
    );
    assert_eq!(rig.batch.len(), 1);
}
