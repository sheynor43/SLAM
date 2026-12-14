use super::*;

/// Popup fills are denser than buttons so the controls under a menu do not compete with its text.
#[derive(Clone, Copy)]
pub(crate) enum Surface {
    Button,
    Popup,
}

pub(crate) fn fill(shapes: &mut ShapeBatch, plate: &Shape, surface: Surface, theme: &Theme) {
    match theme.toolbar_style {
        ToolbarStyle::Glass => {
            let strength = match surface {
                Surface::Button => 0.72,
                Surface::Popup => 0.91,
            };
            let tint = |amount: f32, alpha: f32| Color {
                r: plate.colour.r + (theme.text.r - plate.colour.r) * amount,
                g: plate.colour.g + (theme.text.g - plate.colour.g) * amount,
                b: plate.colour.b + (theme.text.b - plate.colour.b) * amount,
                a: plate.colour.a * alpha,
            };
            shapes.push_shape(&Shape {
                colour: tint(0.10, (strength + 0.06_f32).min(1.0_f32)),
                gradient: Some(Gradient::Vertical(tint(0.018, strength))),
                ..*plate
            });
        }
        ToolbarStyle::Fade => {
            let bottom = match surface {
                Surface::Button => 0.45,
                Surface::Popup => 0.82,
            };
            shapes.push_shape(&Shape {
                colour: faded(plate.colour, 0.98),
                gradient: Some(Gradient::Vertical(faded(plate.colour, bottom))),
                ..*plate
            });
        }
        ToolbarStyle::Solid | ToolbarStyle::Floating => shapes.push_shape(plate),
    }
}

pub(crate) fn rim(shapes: &mut ShapeBatch, plate: &Shape, theme: &Theme, scale: f32) {
    if theme.toolbar_style == ToolbarStyle::Glass {
        shapes.push_shape(&Shape {
            outline: scale,
            colour: faded(theme.text, 0.20 * plate.colour.a),
            ..*plate
        });
    }
}

/// A rounded control distinct from the ordinary buttons on the settings page.
pub(crate) fn button(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    colour: Color,
    theme: &Theme,
    scale: f32,
) {
    let plate = Shape {
        radius: theme.button_radius * scale,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            colour,
        )
    };
    fill(shapes, &plate, Surface::Button, theme);
    rim(shapes, &plate, theme, scale);
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_render::{Extent, Origin, atlas::UvRect, textures::TextureId};

    #[test]
    fn styled_buttons_and_lists_have_a_gradient_and_glass_has_a_rim() {
        let white = AtlasRegion {
            texture: TextureId(0),
            uv: UvRect::FULL,
            size: Extent::new(1, 1),
            origin: Origin::new(0, 0),
        };
        let plate = Shape::new(
            white.texture,
            white.uv,
            [0.0, 0.0],
            [120.0, 30.0],
            Color::rgb(0.20, 0.15, 0.31),
        );
        let mut batch = ShapeBatch::with_capacity(2);
        for surface in [Surface::Button, Surface::Popup] {
            for style in [ToolbarStyle::Solid, ToolbarStyle::Fade, ToolbarStyle::Glass] {
                let theme = Theme {
                    toolbar_style: style,
                    ..Theme::default()
                };
                batch.clear();
                fill(&mut batch, &plate, surface, &theme);
                rim(&mut batch, &plate, &theme, 1.0);
                assert_eq!(
                    batch.len(),
                    if style == ToolbarStyle::Glass { 2 } else { 1 }
                );
                let vertices = batch.vertices();
                assert_eq!(
                    vertices[0].colour == vertices[2].colour,
                    style == ToolbarStyle::Solid
                );
                if style != ToolbarStyle::Solid {
                    assert!(vertices[0].colour[3] < 1.0);
                }
            }
        }
    }
}
