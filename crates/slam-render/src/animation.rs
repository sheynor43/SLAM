//! Images of the results layouts (ADR-0301): a still PNG or JPEG, or an animated GIF whose
//! frames are laid out in one texture, a grid of equal cells, so that each frame is a part
//! of one texture. Runs on any thread; the draw thread only uploads the result.

use std::io::Cursor;

use crate::hal::Extent;
use crate::image::{Image, ImageError, ImageLimits, decode_image};

/// What a GIF may hold at most (ADR-0301).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationLimits {
    /// The longest side of a frame and of the texture of all frames.
    pub max_side: u32,
    pub max_frames: u32,
    /// Bytes of the file, and of the decoded frames together.
    pub max_bytes: usize,
}

impl Default for AnimationLimits {
    fn default() -> Self {
        Self {
            max_side: 2048,
            max_frames: 256,
            max_bytes: 64 << 20,
        }
    }
}

/// An image laid out for one texture: one cell for a still image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Animation {
    /// The frames, `columns` to a row, each `cell` big, from the top left.
    pub texture: Image,
    pub cell: Extent,
    pub columns: u32,
    /// How long each frame shows, ms; one entry per frame.
    pub delays_ms: Vec<u16>,
    /// The size the image is shown at, before its element's scale: the file's, even when
    /// the cells were made smaller to fit the texture.
    pub size: Extent,
}

impl Animation {
    pub fn frames(&self) -> u32 {
        self.delays_ms.len() as u32
    }

    /// The whole loop, ms.
    pub fn length_ms(&self) -> u32 {
        self.delays_ms.iter().map(|d| u32::from(*d)).sum()
    }

    /// The frame shown `ms` into the loop.
    pub fn frame_at(delays_ms: &[u16], ms: u64) -> usize {
        let length: u64 = delays_ms.iter().map(|d| u64::from(*d)).sum();
        if length == 0 || delays_ms.len() < 2 {
            return 0;
        }
        let mut at = ms % length;
        for (i, d) in delays_ms.iter().enumerate() {
            let d = u64::from(*d);
            if at < d {
                return i;
            }
            at -= d;
        }
        delays_ms.len() - 1
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AnimationError {
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("invalid GIF: {0}")]
    Gif(#[from] gif::DecodingError),
    #[error("the GIF has no frames")]
    Empty,
    #[error("the image exceeds the limits")]
    TooLarge,
}

const GIF_SIGNATURE: &[u8] = b"GIF8";

/// Decodes a PNG, a JPEG or a GIF, by the file's signature.
pub fn decode_animation(
    bytes: &[u8],
    limits: AnimationLimits,
) -> Result<Animation, AnimationError> {
    if bytes.len() > limits.max_bytes {
        return Err(AnimationError::TooLarge);
    }
    if !bytes.starts_with(GIF_SIGNATURE) {
        let image = decode_image(
            bytes,
            ImageLimits {
                max_side: limits.max_side,
                max_bytes: limits.max_bytes,
            },
        )?;
        return Ok(Animation {
            cell: image.size,
            size: image.size,
            columns: 1,
            delays_ms: vec![0],
            texture: image,
        });
    }
    decode_gif(bytes, limits)
}

/// Whether `bytes` start as a GIF.
pub fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(GIF_SIGNATURE)
}

/// A GIF's frames composed as a viewer shows them, laid out in a grid that fits a texture of
/// `max_side`; the cells are made smaller when the frames would not fit.
fn decode_gif(bytes: &[u8], limits: AnimationLimits) -> Result<Animation, AnimationError> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    options.set_memory_limit(gif::MemoryLimit::Bytes(
        std::num::NonZeroU64::new(limits.max_bytes as u64).ok_or(AnimationError::TooLarge)?,
    ));
    let mut decoder = options.read_info(Cursor::new(bytes))?;
    let (width, height) = (u32::from(decoder.width()), u32::from(decoder.height()));
    if width == 0 || height == 0 || width > limits.max_side || height > limits.max_side {
        return Err(AnimationError::TooLarge);
    }
    let frame_bytes = (width * height * 4) as usize;
    let mut canvas = vec![0u8; frame_bytes];
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut delays = Vec::new();
    while let Some(frame) = decoder.read_next_frame()? {
        if frames.len() as u32 >= limits.max_frames
            || (frames.len() + 2) * frame_bytes > limits.max_bytes
        {
            break;
        }
        let saved = (frame.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
        let (left, top) = (u32::from(frame.left), u32::from(frame.top));
        let (fw, fh) = (u32::from(frame.width), u32::from(frame.height));
        for y in 0..fh {
            let cy = top + y;
            if cy >= height {
                break;
            }
            for x in 0..fw {
                let cx = left + x;
                if cx >= width {
                    break;
                }
                let from = ((y * fw + x) * 4) as usize;
                let Some(pixel) = frame.buffer.get(from..from + 4) else {
                    continue;
                };
                if pixel[3] > 0 {
                    let to = ((cy * width + cx) * 4) as usize;
                    canvas[to..to + 4].copy_from_slice(pixel);
                }
            }
        }
        frames.push(canvas.clone());
        // Browsers show delays under 20 ms as 100 ms.
        let delay = frame.delay.saturating_mul(10);
        delays.push(if delay < 20 { 100 } else { delay });
        match frame.dispose {
            gif::DisposalMethod::Background => {
                for y in top..(top + fh).min(height) {
                    let row = ((y * width + left) * 4) as usize;
                    let end = ((y * width + (left + fw).min(width)) * 4) as usize;
                    canvas[row..end].fill(0);
                }
            }
            gif::DisposalMethod::Previous => {
                if let Some(saved) = saved {
                    canvas = saved;
                }
            }
            _ => {}
        }
    }
    if frames.is_empty() {
        return Err(AnimationError::Empty);
    }
    let count = frames.len() as u32;
    let columns = (count as f64).sqrt().ceil() as u32;
    let rows = count.div_ceil(columns);
    // The cells shrink by a whole factor until the grid fits.
    let mut shrink = 1;
    while (width.div_ceil(shrink) * columns).max(height.div_ceil(shrink) * rows) > limits.max_side {
        shrink += 1;
    }
    let cell = Extent::new(width.div_ceil(shrink), height.div_ceil(shrink));
    let atlas_w = cell.width * columns;
    let atlas_h = cell.height * rows;
    let mut pixels = vec![0u8; (atlas_w * atlas_h * 4) as usize];
    for (i, frame) in frames.iter().enumerate() {
        let (col, row) = (i as u32 % columns, i as u32 / columns);
        for y in 0..cell.height {
            for x in 0..cell.width {
                let (sx, sy) = ((x * shrink).min(width - 1), (y * shrink).min(height - 1));
                let from = ((sy * width + sx) * 4) as usize;
                let to = (((row * cell.height + y) * atlas_w + col * cell.width + x) * 4) as usize;
                pixels[to..to + 4].copy_from_slice(&frame[from..from + 4]);
            }
        }
    }
    Ok(Animation {
        texture: Image {
            size: Extent::new(atlas_w, atlas_h),
            pixels,
        },
        cell,
        columns,
        delays_ms: delays,
        size: Extent::new(width, height),
    })
}

#[cfg(test)]
mod tests;
