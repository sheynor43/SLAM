//! The settings panel's draw layers (ADR-0211): the panel, the list clipped to its viewport,
//! and what lies over the list. The shell and the screenshot tool both draw them.

use slam_render::ScissorRect;
use slam_ui::menu::Rect;
use slam_ui::settings_screen::PanelLayers;

/// One layer: it ends at `shapes_end`/`text_end` (it starts where the one before ended) and is
/// drawn clipped to `clip` when it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelLayer {
    pub shapes_end: u32,
    pub text_end: u32,
    pub clip: Option<ScissorRect>,
}

/// How many layers [`panel_layers`] gives.
pub const PANEL_LAYER_COUNT: usize = 4;

/// The pixels of a viewport `rect`, rounded outwards.
pub fn clip_rect(rect: &Rect) -> ScissorRect {
    ScissorRect::from_f32(rect.x, rect.y, rect.width, rect.height)
}

/// The layers of the panel's quads: the panel itself, the clipped list, what lies over the
/// list, and the skin preview's sprites (`preview_from` is where they start in the shapes;
/// they write no text) over the strip, clipped to the list as well. `end` is the shape and
/// text counts after everything.
pub fn panel_layers(
    split: &PanelLayers,
    preview_from: u32,
    end: (u32, u32),
) -> [PanelLayer; PANEL_LAYER_COUNT] {
    let clip = Some(clip_rect(&split.clip));
    [
        PanelLayer {
            shapes_end: split.list.0,
            text_end: split.list.1,
            clip: None,
        },
        PanelLayer {
            shapes_end: split.over.0,
            text_end: split.over.1,
            clip,
        },
        PanelLayer {
            shapes_end: preview_from,
            text_end: end.1,
            clip: None,
        },
        PanelLayer {
            shapes_end: end.0,
            text_end: end.1,
            clip,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split() -> PanelLayers {
        PanelLayers {
            list: (10, 20),
            over: (50, 70),
            clip: Rect {
                x: 100.4,
                y: 200.0,
                width: 300.2,
                height: 400.0,
            },
        }
    }

    #[test]
    fn the_layers_are_contiguous_and_ordered() {
        let layers = panel_layers(&split(), 55, (60, 80));
        let mut from = (0, 0);
        for layer in layers {
            assert!(layer.shapes_end >= from.0 && layer.text_end >= from.1);
            from = (layer.shapes_end, layer.text_end);
        }
        assert_eq!(from, (60, 80));
    }

    #[test]
    fn only_the_list_and_the_preview_are_clipped_to_the_viewport() {
        let layers = panel_layers(&split(), 55, (60, 80));
        let clip = ScissorRect::from_f32(100.4, 200.0, 300.2, 400.0);
        assert_eq!(
            clip,
            ScissorRect {
                x: 100,
                y: 200,
                width: 301,
                height: 400
            }
        );
        let clips = layers.map(|layer| layer.clip);
        assert_eq!(clips, [None, Some(clip), None, Some(clip)]);
    }

    #[test]
    fn the_preview_layer_has_no_text() {
        let layers = panel_layers(&split(), 55, (60, 80));
        assert_eq!(layers[3].text_end, layers[2].text_end);
        assert_eq!(layers[2].shapes_end, 55);
    }
}
