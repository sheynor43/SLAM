//! Rendering HAL and backends, sprite batcher, slider meshes, render targets.

pub mod animation;
pub mod atlas;
pub mod blur;
#[cfg(windows)]
pub mod d3d11;
#[cfg(any(test, feature = "fake-device"))]
pub mod fake_device;
pub mod gl;
pub mod grade;
pub mod hal;
pub mod image;
pub mod shape;
pub mod slider;
pub mod sprite;
pub mod textures;
pub mod upload;

/// Shaders of this crate, translated from `shaders/*.wgsl` at build time (ADR-0019).
pub mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

pub use hal::{
    Binding, BindingKind, Blend, BufferDesc, BufferKind, BufferUpdate, Color, DescError, Device,
    DeviceError, DrawError, Extent, GlslShader, HlslShader, IndexFormat, Limits, Origin,
    PipelineDesc, RenderTargetDesc, ScissorRect, Shader, TextureDesc, TextureFormat, TextureUsage,
    VertexAttribute, VertexFormat, VertexLayout,
};
