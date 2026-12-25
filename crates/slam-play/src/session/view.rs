//! The draw side of a play: the playfield's objects and the cursors over them.

use super::*;

/// The draw side of a play.
#[derive(Debug, Clone)]
pub struct PlayView {
    pub circles: HitCircles,
    pub sliders: HitSliders,
    pub spinners: HitSpinners,
    pub follow_points: FollowPoints,
    pub judgements: JudgementView,
    pub cursor: CursorView,
    pub resume: ResumeView,
    /// The smoke of the smoke key (ADR-0159).
    pub smoke: SmokeView,
    /// Whether presses leave ripples (lazer's `ShowCursorRipples`, ADR-0159).
    pub ripples: bool,
    /// The `star2` particles of legacy skins.
    pub particles: crate::particles::CursorParticles,
    /// Flashlight's or Blinds' cover over the objects (ADR-0300).
    pub cover: crate::mod_cover::ModCover,
    /// No Scope's fading of the cursor and the smoke (ADR-0300).
    pub no_scope: Option<crate::no_scope::NoScope>,
    /// Bubbles' size and life, with the mod (ADR-0300).
    pub bubbles: Option<crate::bubbles::BubbleLooks>,
    /// Bloom's growing of the cursor (ADR-0300).
    pub bloom: Option<crate::bloom::Bloom>,
}

impl PlayView {
    /// Writes SLAM's cursor (ADR-0124) for the cursors that were set to draw as such: where
    /// the skin's textures would be, `cursor_gameplay_size` osu!pixels across at the
    /// cursor's size. Allocation-free once `shapes` has room for
    /// [`MAX_CURSOR_SHAPES`](slam_ui::cursor::MAX_CURSOR_SHAPES) twice.
    ///
    /// `tint` multiplies them: [`cursor_flash`] while a press was just blocked.
    pub fn push_slam_cursors(
        &self,
        shapes: &mut slam_render::shape::ShapeBatch,
        theme: &slam_ui::theme::Theme,
        white: Option<AtlasRegion>,
        tint: [f32; 4],
    ) {
        let Some(white) = white else { return };
        let draw = |shapes: &mut slam_render::shape::ShapeBatch,
                    pose: crate::cursor::CursorPose| {
            slam_ui::cursor::push_gameplay_cursor(
                shapes,
                theme,
                white,
                pose.at,
                theme.cursor_gameplay_size * pose.scale,
                pose.expand,
            );
        };
        // Lazer flashes the gameplay cursor only, not the resume overlay's.
        if let Some(pose) = self.cursor.slam_pose() {
            let first = shapes.len();
            draw(shapes, pose);
            if tint != [1.0; 4] {
                shapes.transform_from(first, &slam_render::sprite::Affine::IDENTITY, tint);
            }
        }
        if let Some(pose) = self.resume.cursor().slam_pose() {
            draw(shapes, pose);
        }
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs (ApplyToDrawableRuleset)
    /// Writes the bubbles of `snapshot` drawn at engine time `now_ns`, over the playfield.
    /// Allocation-free once `shapes` has room for
    /// [`MAX_BUBBLE_SHAPES`](crate::bubbles::MAX_BUBBLE_SHAPES).
    pub fn push_bubbles(
        &self,
        shapes: &mut slam_render::shape::ShapeBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        let (Some(looks), Some(white)) = (&self.bubbles, textures.white) else {
            return;
        };
        crate::bubbles::push_bubbles(
            shapes,
            layout,
            &snapshot.bubbles,
            looks,
            snapshot.time_at(now_ns),
            |object| self.judgements.colour(object),
            white,
        );
    }

    /// Writes the ripples of `snapshot` drawn at engine time `now_ns` as lazer's default
    /// rings when they are on and the skin has no `cursor-ripple` (ADR-0159). Allocation-free
    /// once `shapes` has room for [`MAX_RIPPLE_SPRITES`](crate::ripple::MAX_RIPPLE_SPRITES).
    pub fn push_ripple_rings(
        &self,
        shapes: &mut slam_render::shape::ShapeBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        if !self.ripples || textures.cursor.ripple.is_some() || snapshot.state == PlayState::Waiting
        {
            return;
        }
        let Some(white) = textures.white else { return };
        let first = shapes.len();
        crate::ripple::push_rings(
            shapes,
            layout,
            &snapshot.ripples,
            snapshot.time_at(now_ns),
            self.cursor.scale().scale,
            white,
        );
        // The rings are in the turned playfield.
        if let Some(degrees) = self.circles.style.mods.roll(snapshot.time_at(now_ns)) {
            let roll = crate::fun_looks::roll_affine(layout, degrees);
            shapes.transform_from(first, &roll, [1.0; 4]);
        }
        // The rings are in the cursor's container, which No Scope fades.
        if let Some(ns) = &self.no_scope
            && ns.alpha() != 1.0
        {
            let tint = [1.0, 1.0, 1.0, ns.alpha()];
            shapes.transform_from(first, &slam_render::sprite::Affine::IDENTITY, tint);
        }
    }

    /// Writes the playfield's sprites of `snapshot` drawn at engine time `now_ns` on a
    /// surface laid out by `layout`, and the slider bodies to draw between them into `bodies`
    /// (cleared first); the cursor goes on top of the HUD with [`PlayView::push_cursor`].
    /// Allocation-free once `batch` has room.
    pub fn push(
        &mut self,
        batch: &mut SpriteBatch,
        bodies: &mut SliderBodies,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        bodies.clear();
        if snapshot.state != PlayState::Waiting {
            let time = snapshot.time_at(now_ns);
            let [width, height] = layout.window_size();
            let fail = FailFrame::new(snapshot.fail, time, now_ns, width, height);
            let fail = fail.as_ref();
            // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (OsuPlayfield)
            // The smoke is under the spinners and every other object.
            let smoke = textures.cursor.smoke.as_ref();
            self.smoke.update(
                &SmokeFrame {
                    events: &snapshot.smoke,
                    path: &snapshot.cursor_path,
                    time,
                    restarts: snapshot.restarts,
                },
                smoke,
            );
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModNoScope.cs (Update)
            // No Scope updates with the playfield, before the cursor is drawn.
            let cursor_alpha = self.no_scope.as_mut().map_or(1.0, |ns| {
                ns.update(
                    time,
                    snapshot.hud.combo,
                    snapshot.is_break_time,
                    snapshot.restarts,
                )
            });
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBloom.cs (Update)
            // Bloom updates with the playfield too.
            if let Some(bloom) = &mut self.bloom {
                let adjust = bloom.update(
                    time,
                    snapshot.hud.combo,
                    snapshot.is_break_time,
                    snapshot.restarts,
                );
                self.cursor.set_mod_scale(adjust);
            }
            // Everything from the smoke to the approach circles is in the playfield, which
            // Barrel Roll turns.
            let playfield_first = batch.len();
            if let Some(smoke) = smoke {
                let first = batch.len();
                self.smoke.push(batch, layout, time, smoke);
                if cursor_alpha != 1.0 {
                    let tint = [1.0, 1.0, 1.0, cursor_alpha];
                    batch.transform_from(first, &slam_render::sprite::Affine::IDENTITY, tint);
                }
            }
            self.spinners.push(
                batch,
                layout,
                snapshot.spinners.as_slice(),
                time,
                &textures.spinners,
                fail,
            );
            self.follow_points
                .push(batch, layout, time, &textures.follow_points);
            let judgements = &mut self.judgements;
            judgements.update(&snapshot.judgements, snapshot.restarts, time);
            judgements.push_below(batch, layout, time, &textures.judgements);
            push_objects(
                &self.circles,
                &self.sliders,
                batch,
                bodies,
                layout,
                snapshot.circles.as_slice(),
                &snapshot.sliders,
                time,
                &snapshot.shakes,
                ObjectTextures {
                    circles: &textures.circles,
                    sliders: &textures.sliders,
                },
                fail,
            );
            judgements.push_above(batch, layout, time, &textures.judgements);
            push_approaches(
                &self.circles,
                &self.sliders,
                batch,
                layout,
                snapshot.circles.as_slice(),
                snapshot.sliders.as_slice(),
                time,
                &snapshot.shakes,
                &textures.circles,
                fail,
            );
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModBarrelRoll.cs (Update)
            if let Some(degrees) = self.circles.style.mods.roll(time) {
                let roll = crate::fun_looks::roll_affine(layout, degrees);
                batch.transform_from(playfield_first, &roll, [1.0; 4]);
                bodies.transform_from(0, &roll, 1.0);
            }
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (ApplyToDrawableRuleset)
            // The mods' overlays are over the objects, under the combo bursts and the HUD.
            if let Some(white) = textures.white {
                // The cover is outside the turned playfield: it follows the cursor where
                // Barrel Roll draws it.
                let cursor = match self.circles.style.mods.roll(time) {
                    Some(degrees) => layout.to_playfield(crate::fun_looks::roll_forward(
                        layout,
                        degrees,
                        layout.to_window(snapshot.cursor),
                    )),
                    None => snapshot.cursor,
                };
                let playfield_scale = match self.circles.style.mods.roll(time) {
                    Some(_) => crate::fun_looks::BARREL_ROLL_SCALE,
                    None => 1.0,
                };
                let frame = crate::mod_cover::CoverFrame {
                    time,
                    cursor,
                    playfield_scale,
                    combo: snapshot.hud.combo,
                    is_break_time: snapshot.is_break_time,
                    health: snapshot.health,
                    slider_held: self.slider_held(snapshot, time),
                    restarts: snapshot.restarts,
                };
                let textures = crate::mod_cover::CoverTextures {
                    white,
                    mask: textures.flashlight,
                };
                self.cover.push(batch, layout, &frame, textures);
            }
            snapshot.combo_bursts.push(
                batch,
                [width, height],
                time,
                &textures.combo_bursts,
                textures.cursor.star,
            );
        }
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs (OnSliderUpdate)
    /// Whether a slider of `snapshot` is held past its start at game `time`: Flashlight dims
    /// then.
    fn slider_held(&self, snapshot: &PlaySnapshot, time: f64) -> bool {
        if !matches!(self.cover, crate::mod_cover::ModCover::Flashlight(_)) {
            return false;
        }
        snapshot.sliders.as_slice().iter().any(|live| {
            live.tracking
                && self
                    .sliders
                    .visuals
                    .get(live.index)
                    .is_some_and(|slider| time >= slider.timing.start_time)
        })
    }

    /// Writes the cursor of `snapshot` drawn at engine time `now_ns` and its trail; call
    /// once a frame, the trail moves on. While resuming, gameplay's cursor and trail hide
    /// (lazer's `ActiveCursor.Hide`, the trail too here) and the resume overlay's target
    /// and cursor show instead. Allocation-free once `batch` has room for
    /// [`MAX_CURSOR_SPRITES`](crate::cursor::MAX_CURSOR_SPRITES) and
    /// [`MAX_TARGET_SPRITES`](crate::resume::MAX_TARGET_SPRITES).
    ///
    /// `pointer` is the pointer's freshest position in the window's pixels, if the caller
    /// knows it and it is inside the window: while the player moves the cursor
    /// ([`PlaySnapshot::cursor_live`]) the cursor is drawn there, not where the last tick
    /// left it (ADR-0162). The trail keeps to the tick's path.
    #[allow(clippy::too_many_arguments)]
    pub fn push_cursor(
        &mut self,
        batch: &mut SpriteBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        pointer: Option<Vec2>,
        textures: &FrameTextures,
    ) {
        if let Some(ns) = &mut self.no_scope {
            ns.follow_restarts(snapshot.restarts);
        }
        let roll = self.circles.style.mods.roll(snapshot.time_at(now_ns));
        // Under Barrel Roll the pointer is on the turned playfield.
        let pointer = match roll {
            Some(degrees) => pointer.map(|p| crate::fun_looks::roll_back(layout, degrees, p)),
            None => pointer,
        };
        let frame = CursorFrame {
            path: &snapshot.cursor_path,
            position: cursor_position(snapshot, layout, pointer),
            expand: snapshot.cursor_expand,
            time: snapshot.time_at(now_ns),
            restarts: snapshot.restarts,
            now_ns,
            visible: snapshot.state != PlayState::Resuming,
        };
        let ripples = self
            .ripples
            .then_some(())
            .and(textures.cursor.ripple.as_ref());
        let cursor_scale = self.cursor.scale().scale;
        self.particles.update(
            &crate::particles::ParticleFrame {
                time: frame.time,
                cursor: (frame.path.written() > 0).then_some(frame.position),
                break_time: snapshot.is_break_time,
                kiai_tracking: snapshot.kiai_tracking,
                left: snapshot.buttons[0],
                right: snapshot.buttons[1],
                restarts: snapshot.restarts,
            },
            layout,
        );
        let particles = &self.particles;
        let star = textures
            .cursor
            .star
            .as_ref()
            .filter(|_| frame.visible)
            .map(|s| crate::particles::Star::new(s, textures.cursor.config.star_colour));
        let first = batch.len();
        let cursor_first = std::cell::Cell::new(None);
        // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/Cursor/OsuCursorContainer.cs (OsuCursorContainer)
        // The ripples, then the particles, are between the trail and the cursor.
        self.cursor
            .push_with(batch, layout, &frame, &textures.cursor, |batch| {
                if let Some(texture) = ripples {
                    crate::ripple::push_sprites(
                        batch,
                        layout,
                        &snapshot.ripples,
                        frame.time,
                        cursor_scale,
                        texture,
                    );
                }
                if let Some(star) = &star {
                    particles.push(batch, layout, frame.time, star);
                }
                cursor_first.set(Some(batch.len()));
            });
        // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBarrelRoll.cs (Update)
        // The cursor is in the turned playfield; its own sprites turn back.
        if let Some(degrees) = roll {
            if let Some(from) = cursor_first.get() {
                let centre = layout.to_window(frame.position);
                let back = crate::fun_looks::turn_about(centre, -degrees);
                batch.transform_from(from, &back, [1.0; 4]);
            }
            let turn = crate::fun_looks::roll_affine(layout, degrees);
            batch.transform_from(first, &turn, [1.0; 4]);
            // SLAM's own cursor is drawn apart, upright: where the playfield puts it, as large.
            self.cursor.map_slam_pose(|pose| {
                let at = Vec2::new(pose.at[0], pose.at[1]);
                let at = crate::fun_looks::roll_forward(layout, degrees, at);
                crate::cursor::CursorPose {
                    at: [at.x, at.y],
                    scale: pose.scale * crate::fun_looks::BARREL_ROLL_SCALE,
                    ..pose
                }
            });
        }
        let tint = self.cursor_tint(snapshot, now_ns);
        if tint != [1.0; 4] {
            batch.transform_from(first, &slam_render::sprite::Affine::IDENTITY, tint);
        }
        self.push_resume(batch, layout, snapshot, now_ns, textures);
    }

    /// What gameplay's cursor is multiplied by: [`cursor_flash`] after a blocked press, and
    /// No Scope's alpha of the frame.
    pub fn cursor_tint(&self, snapshot: &PlaySnapshot, now_ns: u64) -> [f32; 4] {
        let mut tint = cursor_flash(snapshot, now_ns);
        if let Some(ns) = &self.no_scope {
            tint[3] *= ns.alpha();
        }
        tint
    }

    /// Writes the resume overlay's target alone: with the OS cursor in place of ours
    /// (ADR-0124) the player still has to find the target to resume.
    pub fn push_resume(
        &mut self,
        batch: &mut SpriteBatch,
        layout: &PlayfieldLayout,
        snapshot: &PlaySnapshot,
        now_ns: u64,
        textures: &FrameTextures,
    ) {
        self.resume.push(
            batch,
            layout,
            snapshot,
            now_ns,
            textures.disc,
            &textures.cursor,
        );
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/InputBlockingMod.cs (checkCorrectAction)
/// How long the cursor flashes red after Alternate or Single Tap blocks a press, in ms.
const BLOCKED_FLASH: f64 = 1000.0;

/// The colour the cursor of `snapshot` is tinted with at engine time `now_ns`: red right
/// after a blocked press, back to white over a second (osu-framework's `FlashColour` with
/// `Easing.OutQuint`, interpolated in linear light).
pub fn cursor_flash(snapshot: &PlaySnapshot, now_ns: u64) -> [f32; 4] {
    let Some(blocked) = snapshot.blocked_press else {
        return [1.0; 4];
    };
    let elapsed = snapshot.time_at(now_ns) - blocked;
    if !(0.0..BLOCKED_FLASH).contains(&elapsed) {
        return [1.0; 4];
    }
    let t = crate::circles::Easing::OutQuint.apply(elapsed / BLOCKED_FLASH);
    // Green and blue go from 0 to 1 in linear light; red stays 1.
    let linear = t as f32;
    let srgb = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    [1.0, srgb, srgb, 1.0]
}

/// Where a frame draws the cursor of `snapshot`, in osu!pixels: at `pointer` (window pixels)
/// while the player moves it, else where the last tick left it (ADR-0162).
pub fn cursor_position(
    snapshot: &PlaySnapshot,
    layout: &PlayfieldLayout,
    pointer: Option<Vec2>,
) -> Vec2 {
    match pointer {
        Some(pointer) if snapshot.cursor_live => layout.to_playfield(pointer),
        _ => snapshot.cursor,
    }
}
