//! Drawing the sliders and circles of a frame into the sprite batch and the slider bodies.

use super::*;

/// The skin textures of slider pieces for one frame; missing ones are not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SliderTextures {
    /// `sliderstartcircle` and its overlay, or the hit circle's.
    pub head: PieceTextures,
    /// `sliderendcircle` and its overlay, or the hit circle's; repeats too.
    pub tail: PieceTextures,
    /// `sliderscorepoint`.
    pub tick: Option<SkinSprite>,
    /// `reversearrow`.
    pub arrow: Option<SkinSprite>,
    /// The frames of `sliderb` (`sliderb0`, `sliderb1`, ...); their length is the slider's.
    pub ball: AnimationSprites,
    /// `sliderb-nd` and `sliderb-spec` of the skin that provides the ball.
    pub ball_nd: Option<SkinSprite>,
    pub ball_spec: Option<SkinSprite>,
    /// The frames of `sliderfollowcircle`.
    pub follow: AnimationSprites,
}

/// The most frames an animation draws; later ones are left out.
pub const MAX_ANIMATION_FRAMES: usize = 64;

/// The frames of a looping skin animation for one frame of drawing; empty when it is missing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationSprites {
    frames: [Option<SkinSprite>; MAX_ANIMATION_FRAMES],
    len: usize,
    /// The time each frame is shown, in milliseconds.
    pub frame_length: f64,
}

impl Default for AnimationSprites {
    fn default() -> Self {
        AnimationSprites {
            frames: [None; MAX_ANIMATION_FRAMES],
            len: 0,
            frame_length: slam_skin::SIXTY_FRAME_TIME,
        }
    }
}

impl AnimationSprites {
    /// `frames`, of `frame_length` milliseconds each; the ones past [`MAX_ANIMATION_FRAMES`]
    /// are left out.
    pub fn new(frames: impl IntoIterator<Item = SkinSprite>, frame_length: f64) -> Self {
        let mut animation = AnimationSprites {
            frame_length,
            ..AnimationSprites::default()
        };
        for (slot, frame) in animation.frames.iter_mut().zip(frames) {
            *slot = Some(frame);
            animation.len += 1;
        }
        animation
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The frame shown at `playback` milliseconds from the start when each is shown for
    /// `frame_length` milliseconds; `None` when there are no frames.
    pub fn frame_at(&self, playback: f64, frame_length: f64) -> Option<&SkinSprite> {
        let frame = animation_frame(playback, frame_length, self.len, true);
        self.frames[..self.len].get(frame)?.as_ref()
    }
}

/// One slider body to draw this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyDraw {
    /// Object index of the slider: which mesh.
    pub index: u32,
    /// The body goes before this sprite of the batch (the batch's length when recorded).
    pub before_sprite: u32,
    /// The slider's position in osu!pixels: the origin of its mesh.
    pub position: Vec2,
    /// Path radius in osu!pixels.
    pub radius: f32,
    /// Snaking range in path length.
    pub range: (f32, f32),
    /// Straight-alpha tint: the dim and the fades.
    pub tint: [f32; 4],
    /// Index of the gradient in [`SliderVisuals::gradient`].
    pub gradient: usize,
    /// Where the body goes in window pixels after it is placed (the fail animation's fall).
    pub transform: Affine,
}

/// The slider bodies of a frame, in drawing order. Holds [`MAX_LIVE_SLIDERS`] without
/// allocating.
#[derive(Debug, Clone)]
pub struct SliderBodies {
    draws: Vec<BodyDraw>,
}

impl Default for SliderBodies {
    fn default() -> Self {
        Self::new()
    }
}

impl SliderBodies {
    pub fn new() -> Self {
        SliderBodies {
            draws: Vec::with_capacity(MAX_LIVE_SLIDERS),
        }
    }

    pub fn clear(&mut self) {
        self.draws.clear();
    }

    pub fn as_slice(&self) -> &[BodyDraw] {
        &self.draws
    }

    fn push(&mut self, draw: BodyDraw) {
        // A snapshot holds at most `MAX_LIVE_SLIDERS`; never grow in a frame.
        if self.draws.len() < self.draws.capacity() {
            self.draws.push(draw);
        }
    }

    pub fn len(&self) -> usize {
        self.draws.len()
    }

    pub fn is_empty(&self) -> bool {
        self.draws.is_empty()
    }

    /// Moves the bodies from the `first`-th on by `map` and multiplies their alpha.
    pub fn transform_from(&mut self, first: usize, map: &Affine, alpha: f32) {
        for draw in self.draws.iter_mut().skip(first) {
            draw.transform = map.then_after(&draw.transform);
            draw.tint[3] *= alpha;
        }
    }
}

/// Everything the draw side keeps to draw the sliders of a play.
#[derive(Debug, Clone)]
pub struct HitSliders {
    pub visuals: SliderVisuals,
    pub snaking: Snaking,
    pub arrows: ArrowStyle,
    pub ball: BallStyle,
}

/// The textures of one frame for [`push_objects`].
#[derive(Debug, Clone, Copy)]
pub struct ObjectTextures<'a> {
    pub circles: &'a CircleTextures,
    pub sliders: &'a SliderTextures,
}

/// Writes the sprites of the `circles` and `sliders` alive at game `time` in lazer's
/// drawing order, and records the slider bodies between them in `bodies`. Objects starting
/// earlier are on top; within a slider, the body, the tail, the ticks, the repeats, the head's
/// circle, the reverse arrows, the head's overlay and number, then the follow circle and the
/// ball. The approach circles go above them with [`push_approaches`]. Objects in `shakes` are
/// moved by their shake.
#[allow(clippy::too_many_arguments)]
pub fn push_objects(
    hit_circles: &HitCircles,
    hit_sliders: &HitSliders,
    batch: &mut SpriteBatch,
    bodies: &mut SliderBodies,
    layout: &PlayfieldLayout,
    circles: &[LiveCircle],
    live_sliders: &LiveSliders,
    time: f64,
    shakes: &ObjectShakes,
    textures: ObjectTextures<'_>,
    fail: Option<&FailFrame>,
) {
    let style = &hit_circles.style;
    let snaking = hit_sliders.snaking;
    let visuals = &hit_sliders.visuals;
    let sliders = live_sliders.as_slice();
    // One flash for every piece: it follows the track's beats, not the objects' times.
    let kiai_flash = hit_circles.kiai.alpha(time);

    // Later objects first: merge both lists by descending object index.
    let (mut c, mut s) = (circles.len(), sliders.len());
    while c > 0 || s > 0 {
        let take_circle = s == 0 || (c > 0 && circles[c - 1].index > sliders[s - 1].index);
        if take_circle {
            c -= 1;
            let live = &circles[c];
            if let Some(circle) = hit_circles.visuals.get(live.index) {
                let first = batch.len();
                let pose = CirclePose {
                    kiai_flash,
                    ..circle_pose(circle, live.judgement, time, style)
                };
                let piece = PieceTextures::from(textures.circles);
                let all = PieceLayers::All;
                let circles = textures.circles;
                hit_circles.push_piece(batch, layout, circle, &pose, 1.0, piece, circles, all);
                turn_piece_back(batch, first, style, circle, time, layout);
                let shake = circle_shake(shakes, live.index, circle, live.judgement, time);
                if let Some(shift) = shake_shift(shake, layout) {
                    batch.transform_from(first, &shift, [1.0; 4]);
                }
                // The shake is inside the drawable that a mod's tween scales and turns.
                if let Some(map) = tween_map(style, TweenTarget::Circle, circle, time, layout) {
                    batch.transform_from(first, &map, [1.0; 4]);
                }
                if let Some(map) = depth_map(style, circle, None, time, layout) {
                    batch.transform_from(first, &map, [1.0; 4]);
                }
                // A mod's motion or pull moves the drawable itself.
                let offset =
                    circle_motion(style, circle, live.motion_theta, time) + live.pull_offset;
                if let Some(shift) = shift_affine(offset, layout) {
                    batch.transform_from(first, &shift, [1.0; 4]);
                }
                if let Some(fail) = fail {
                    let map = fail.drop(live.index, appear(circle), circle.position, layout);
                    batch.transform_from(first, &map, [1.0, 1.0, 1.0, fail.objects_alpha]);
                }
            }
        } else {
            s -= 1;
            let live = &sliders[s];
            if let Some(slider) = visuals.get(live.index) {
                let (first, first_body) = (batch.len(), bodies.len());
                let mut pose = slider_pose(slider, live, time, style, snaking);
                pose.head.kiai_flash = kiai_flash;
                pose.kiai_flash = kiai_flash;
                let nested = Nested {
                    visuals: visuals.nested(slider),
                    judgements: live_sliders.nested(s),
                };
                push_slider(
                    hit_circles,
                    hit_sliders,
                    batch,
                    bodies,
                    layout,
                    live,
                    slider,
                    &pose,
                    nested,
                    time,
                    SliderShake::new(shakes, live, slider, time, layout)
                        .with_head_transform(tween_map(
                            style,
                            TweenTarget::SliderHead,
                            &slider.head,
                            time,
                            layout,
                        ))
                        .with_head_transform(shift_affine(
                            head_motion(style, slider, time),
                            layout,
                        )),
                    textures,
                );
                // A mod's tween of the slider scales everything in it about its head, and a
                // mod's motion moves it all.
                if let Some(map) = tween_map(style, TweenTarget::Slider, &slider.head, time, layout)
                {
                    batch.transform_from(first, &map, [1.0; 4]);
                    bodies.transform_from(first_body, &map, 1.0);
                }
                if let Some(map) =
                    depth_map(style, &slider.head, Some(slider.duration()), time, layout)
                {
                    batch.transform_from(first, &map, [1.0; 4]);
                    bodies.transform_from(first_body, &map, 1.0);
                }
                let offset =
                    slider_motion(style, slider, live.motion_theta, time) + live.pull_offset;
                if let Some(shift) = shift_affine(offset, layout) {
                    batch.transform_from(first, &shift, [1.0; 4]);
                    bodies.transform_from(first_body, &shift, 1.0);
                }
                if let Some(fail) = fail {
                    // Lazer's `DrawableSlider` pivots at its head (`OriginPosition` is the
                    // path's start).
                    let head = &slider.head;
                    let map = fail.drop(live.index, appear(head), head.position, layout);
                    let alpha = fail.objects_alpha;
                    batch.transform_from(first, &map, [1.0, 1.0, 1.0, alpha]);
                    bodies.transform_from(first_body, &map, alpha);
                }
            }
        }
    }
}

/// Where a shake `offset` in osu!pixels moves an object, in window pixels; `None` while it
/// stands still. The shake is inside the object, so it applies before the fail animation.
fn shake_shift(offset: f32, layout: &PlayfieldLayout) -> Option<Affine> {
    (offset != 0.0).then(|| Affine::about([0.0, 0.0], 1.0, 0.0, [offset * layout.scale(), 0.0]))
}

/// The shake offset at `time` of the circle (or slider head) `circle` of object `index`, judged
/// as `judgement`: its shake container is inside its scale container.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs (load)
fn circle_shake(
    shakes: &ObjectShakes,
    index: u32,
    circle: &CircleVisual,
    judgement: Option<CircleJudgement>,
    time: f64,
) -> f32 {
    shakes.offset_until(index, time, judgement.map(|j| j.time)) * circle.scale
}

/// Where a slider's shake moves its parts at a frame, in window pixels.
#[derive(Debug, Clone, Copy)]
struct SliderShake {
    /// The body, tail, ticks and repeats: the slider's own, unscaled shake container, until
    /// the slider is judged.
    body: Option<Affine>,
    /// The head's circle, overlay, number and approach circle: the head's shake container,
    /// until the head is judged.
    head: Option<Affine>,
}

/// The transform of a mod's tween (Grow, Deflate, Spin In) of `target`, whose circle (a
/// slider's head) is `circle`, at game `time`, in window pixels about the circle; `None`
/// without one or for the spared first object.
fn tween_map(
    style: &CircleStyle,
    target: TweenTarget,
    circle: &CircleVisual,
    time: f64,
    layout: &PlayfieldLayout,
) -> Option<Affine> {
    let tween = style.mods.tween.filter(|_| !circle.first_object)?;
    let transform = tween.transform(target, appear(circle), circle.time_preempt, time);
    if transform == DrawableTransform::IDENTITY {
        return None;
    }
    let pivot = layout.to_window(circle.position);
    Some(crate::fun_looks::tween_affine(
        transform,
        [pivot.x, pivot.y],
    ))
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (processHitObject, processSlider)
/// Depth's move and scale of a circle, or of a slider lasting `duration` whose head is
/// `circle`, at game `time`, in window pixels; `None` without it.
fn depth_map(
    style: &CircleStyle,
    circle: &CircleVisual,
    duration: Option<f64>,
    time: f64,
    layout: &PlayfieldLayout,
) -> Option<Affine> {
    let (depth, _) = style.mods.depth?;
    let pose = depth.pose(
        circle.position,
        circle.start_time,
        circle.time_preempt,
        duration,
        time,
    );
    let pivot = layout.to_window(circle.position);
    let shift = (pose.position - circle.position) * layout.scale();
    Some(Affine::about(
        [pivot.x, pivot.y],
        pose.scale,
        0.0,
        [shift.x, shift.y],
    ))
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBarrelRoll.cs (ApplyToDrawableHitObject)
/// Turns the circle piece of `circle` written from `first` back against Barrel Roll, so that
/// it stands upright on the turning playfield.
fn turn_piece_back(
    batch: &mut SpriteBatch,
    first: usize,
    style: &CircleStyle,
    circle: &CircleVisual,
    time: f64,
    layout: &PlayfieldLayout,
) {
    if let Some(degrees) = style.mods.roll(time) {
        let centre = layout.to_window(circle.position);
        batch.transform_from(first, &turn_about(centre, -degrees), [1.0; 4]);
    }
}

/// Where a mod's motion has moved `circle`'s drawable at game `time`, in osu!pixels.
fn circle_motion(style: &CircleStyle, circle: &CircleVisual, theta: f32, time: f64) -> Vec2 {
    let timing = CircleMods::circle_timing(circle);
    motion_offset(style.mods.motion, &timing, theta, circle.position, time)
}

/// Where a mod's motion has moved `slider`'s drawable at game `time`, in osu!pixels: its
/// timing is the slider's, with the slider's own fade-in and its duration.
fn slider_motion(style: &CircleStyle, slider: &SliderVisual, theta: f32, time: f64) -> Vec2 {
    let timing = MotionTiming {
        start_time: slider.head.start_time,
        time_preempt: slider.head.time_preempt,
        time_fade_in: slider.time_fade_in,
        duration: Some(slider.end_time - slider.head.start_time),
    };
    motion_offset(
        style.mods.motion,
        &timing,
        theta,
        slider.head.position,
        time,
    )
}

/// Where Wiggle has moved `slider`'s head inside the slider at game `time`.
fn head_motion(style: &CircleStyle, slider: &SliderVisual, time: f64) -> Vec2 {
    let head = &slider.head;
    nested_offset(style.mods.motion, head.start_time, head.time_preempt, time)
}

impl SliderShake {
    /// `transform`, the head's own tween or motion, around what the head has already.
    fn with_head_transform(mut self, tween: Option<Affine>) -> Self {
        if let Some(tween) = tween {
            self.head = Some(match self.head {
                Some(shake) => tween.then_after(&shake),
                None => tween,
            });
        }
        self
    }

    fn new(
        shakes: &ObjectShakes,
        live: &LiveSlider,
        slider: &SliderVisual,
        time: f64,
        layout: &PlayfieldLayout,
    ) -> Self {
        let judged = live.judgement.map(|j| j.time);
        let body = shakes.offset_until(live.index, time, judged);
        let head = circle_shake(shakes, live.index, &slider.head, live.head, time);
        SliderShake {
            body: shake_shift(body, layout),
            head: shake_shift(head, layout),
        }
    }
}

/// When an object becomes alive (lazer's `LifetimeStart` of an osu! object): its fade-in
/// starts a preempt before it.
fn appear(circle: &CircleVisual) -> f64 {
    circle.start_time - circle.time_preempt
}

/// Writes the approach circles of the live `circles` and `sliders`' heads at game `time`, in
/// start time order: lazer's playfield proxies them into a layer above all objects and
/// judgements. Each shakes with its circle or slider head.
#[allow(clippy::too_many_arguments)]
pub fn push_approaches(
    hit_circles: &HitCircles,
    hit_sliders: &HitSliders,
    batch: &mut SpriteBatch,
    layout: &PlayfieldLayout,
    circles: &[LiveCircle],
    sliders: &[LiveSlider],
    time: f64,
    shakes: &ObjectShakes,
    textures: &CircleTextures,
    fail: Option<&FailFrame>,
) {
    let style = &hit_circles.style;
    let visuals = &hit_sliders.visuals;
    // Lazer's proxies draw the approach circles where their objects are, which a mod's motion
    // moves.
    let drop = |batch: &mut SpriteBatch,
                first: usize,
                index: u32,
                circle: &CircleVisual,
                judgement,
                motion: Vec2| {
        let shake = circle_shake(shakes, index, circle, judgement, time);
        if let Some(shift) = shake_shift(shake, layout) {
            batch.transform_from(first, &shift, [1.0; 4]);
        }
        if let Some(shift) = shift_affine(motion, layout) {
            batch.transform_from(first, &shift, [1.0; 4]);
        }
        if let Some(fail) = fail {
            let map = fail.drop(index, appear(circle), circle.position, layout);
            batch.transform_from(first, &map, [1.0, 1.0, 1.0, fail.objects_alpha]);
        }
    };
    let Some(approach) = &textures.approach else {
        return;
    };
    let hole = textures.approach_hole;
    let (mut c, mut s) = (0, 0);
    while c < circles.len() || s < sliders.len() {
        let take_circle =
            s == sliders.len() || (c < circles.len() && circles[c].index < sliders[s].index);
        if take_circle {
            let live = &circles[c];
            c += 1;
            if let Some(circle) = hit_circles.visuals.get(live.index)
                && style.mods.shows_approach_circles()
            {
                let first = batch.len();
                let pose = circle_pose(circle, live.judgement, time, style);
                push_approach(batch, layout, circle, &pose, 1.0, approach, hole);
                if let Some(map) = depth_map(style, circle, None, time, layout) {
                    batch.transform_from(first, &map, [1.0; 4]);
                }
                let motion =
                    circle_motion(style, circle, live.motion_theta, time) + live.pull_offset;
                drop(batch, first, live.index, circle, live.judgement, motion);
            }
        } else {
            let live = &sliders[s];
            s += 1;
            if let Some(slider) = visuals.get(live.index)
                && style.mods.shows_approach_circles()
            {
                let first = batch.len();
                let pose = circle_pose(&slider.head, live.head, time, style);
                let parent = slider_alpha(slider, live, time);
                let head = &slider.head;
                push_approach(batch, layout, head, &pose, parent, approach, hole);
                if let Some(map) = depth_map(style, head, Some(slider.duration()), time, layout) {
                    batch.transform_from(first, &map, [1.0; 4]);
                }
                let motion = slider_motion(style, slider, live.motion_theta, time)
                    + head_motion(style, slider, time)
                    + live.pull_offset;
                drop(batch, first, live.index, &slider.head, live.head, motion);
            }
        }
    }
}

/// A slider's nested objects: static data and judgements, in the beatmap's order.
#[derive(Debug, Clone, Copy)]
struct Nested<'a> {
    visuals: &'a [NestedVisual],
    /// Empty when they did not fit in the snapshot: then ticks and repeats are not drawn.
    judgements: &'a [Option<CircleJudgement>],
}

impl<'a> Nested<'a> {
    /// The ticks or repeats (`repeats`) with their judgements.
    fn pieces(
        self,
        repeats: bool,
    ) -> impl Iterator<Item = (&'a NestedVisual, Option<CircleJudgement>)> {
        let complete = self.visuals.len() == self.judgements.len();
        self.visuals
            .iter()
            .zip(self.judgements)
            .filter(move |(v, _)| {
                complete
                    && match v.piece {
                        NestedPiece::Tick => !repeats,
                        NestedPiece::Repeat { .. } => repeats,
                        NestedPiece::Head | NestedPiece::Tail => false,
                    }
            })
            .map(|(v, j)| (v, *j))
    }
}

/// Writes an end circle (a tail or a repeat) of `slider` at `position`.
#[allow(clippy::too_many_arguments)]
fn push_end_circle(
    batch: &mut SpriteBatch,
    layout: &PlayfieldLayout,
    slider: &SliderVisual,
    position: Vec2,
    brightness: f32,
    alpha: f32,
    scale: f32,
    kiai_flash: f32,
    pieces: &PieceTextures,
) {
    if alpha <= 0.0 {
        return;
    }
    let centre = layout.to_window(position);
    let scale = slider.head.scale * layout.scale() * scale;
    if let Some(t) = &pieces.circle {
        let size = Vec2::new(t.size.x * scale, t.size.y * scale);
        let colour = tint(slider.head.colour, brightness, alpha);
        batch.push(&centred(t, centre, size, colour));
    }
    if let Some(t) = &pieces.overlay {
        let size = Vec2::new(t.size.x * scale, t.size.y * scale);
        let colour = tint(Color::WHITE, brightness, alpha);
        batch.push(&centred(t, centre, size, colour));
    }
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/LegacyKiaiFlashingDrawable.cs
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyMainCirclePiece.cs (load)
    // The tail is a `LegacyMainCirclePiece("sliderendcircle", false)`: the flash, a second
    // circle sprite additive in the brightened combo colour, is proxied above its overlay.
    if kiai_flash > 0.0
        && let Some(t) = &pieces.circle
    {
        let size = Vec2::new(t.size.x * scale, t.size.y * scale);
        let colour = tint(kiai_lit(slider.head.colour), brightness, alpha * kiai_flash);
        let mut sprite = centred(t, centre, size, colour);
        sprite.blend = Blend::Additive;
        batch.push(&sprite);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_slider(
    hit_circles: &HitCircles,
    hit_sliders: &HitSliders,
    batch: &mut SpriteBatch,
    bodies: &mut SliderBodies,
    layout: &PlayfieldLayout,
    live: &LiveSlider,
    slider: &SliderVisual,
    pose: &SliderPose,
    nested: Nested<'_>,
    time: f64,
    shake: SliderShake,
    textures: ObjectTextures<'_>,
) {
    if pose.object_alpha <= 0.0 {
        return;
    }
    let (first, first_body) = (batch.len(), bodies.len());
    let body_alpha = pose.object_alpha * pose.body_alpha;
    if body_alpha > 0.0 {
        let b = pose.body_brightness;
        bodies.push(BodyDraw {
            index: live.index,
            // Sprite counts fit in `u32`, as the batch's quad indices assume.
            before_sprite: batch.len() as u32,
            position: slider.head.position,
            radius: slider.radius,
            range: range_distances(slider.distance, pose.range),
            tint: [b, b, b, body_alpha],
            gradient: slider.gradient,
            transform: Affine::IDENTITY,
        });
    }

    let tail = &pose.tail;
    push_end_circle(
        batch,
        layout,
        slider,
        slider.tail.position,
        tail.brightness,
        pose.object_alpha * tail.object_alpha * tail.piece_alpha * tail.sprite_alpha,
        tail.sprite_scale,
        pose.kiai_flash,
        &textures.sliders.tail,
    );

    let style = &hit_circles.style;
    if let Some(t) = &textures.sliders.tick {
        for (tick, judgement) in nested.pieces(false) {
            let p = tick_pose(tick, judgement, time, style);
            let alpha = pose.object_alpha * p.alpha;
            if alpha <= 0.0 {
                continue;
            }
            let scale = slider.head.scale * layout.scale() * p.scale;
            let size = Vec2::new(t.size.x * scale, t.size.y * scale);
            let colour = tint(Color::WHITE, 1.0, alpha);
            // Wiggle jumps each tick inside its slider too.
            let motion = nested_offset(style.mods.motion, tick.start_time, tick.time_preempt, time);
            let centre = layout.to_window(tick.position + motion);
            batch.push(&centred(t, centre, size, colour));
        }
    }
    let repeat_pose = |repeat: &NestedVisual, judgement| {
        let (snaking, arrows) = (hit_sliders.snaking, hit_sliders.arrows);
        repeat_pose(slider, repeat, judgement, time, style, snaking, arrows)
    };
    for (repeat, judgement) in nested.pieces(true) {
        let p = repeat_pose(repeat, judgement);
        push_end_circle(
            batch,
            layout,
            slider,
            repeat.position,
            pose.body_brightness,
            pose.object_alpha * p.object_alpha * p.piece_alpha * p.sprite_alpha,
            p.sprite_scale,
            pose.kiai_flash,
            &textures.sliders.tail,
        );
    }

    // The head's circle, the reverse arrows, then the head's overlay and number: the slider
    // proxies the head's overlay layer above the arrows in its overlay container.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderHeadHitCircle.cs
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyReverseArrow.cs (onHitObjectApplied)
    let head = |batch: &mut SpriteBatch, layers| {
        hit_circles.push_piece(
            batch,
            layout,
            &slider.head,
            &pose.head,
            pose.object_alpha,
            textures.sliders.head,
            textures.circles,
            layers,
        );
    };
    // The head shakes itself and the slider's shake container, each its own way; the ball is
    // in neither.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs (load, Shake)
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderHead.cs (Shake)
    let shift = |batch: &mut SpriteBatch, first: usize, shift: Option<Affine>| {
        if let Some(shift) = shift {
            batch.transform_from(first, &shift, [1.0; 4]);
        }
    };
    shift(batch, first, shake.body);
    if let Some(body) = shake.body {
        bodies.transform_from(first_body, &body, 1.0);
    }
    let head_circle = batch.len();
    head(batch, PieceLayers::Circle);
    turn_piece_back(batch, head_circle, style, &slider.head, time, layout);
    shift(batch, head_circle, shake.head);
    let arrows = batch.len();
    if let Some(t) = &textures.sliders.arrow {
        let accent = hit_sliders.arrows.colour(slider.head.colour);
        for (repeat, judgement) in nested.pieces(true) {
            let p = repeat_pose(repeat, judgement);
            let alpha = pose.object_alpha * p.object_alpha * p.arrow_alpha;
            if alpha <= 0.0 {
                continue;
            }
            let scale = slider.head.scale * layout.scale() * p.arrow_scale;
            let size = Vec2::new(t.size.x * scale, t.size.y * scale);
            let colour = tint(accent, pose.body_brightness, alpha);
            let mut sprite = centred(t, layout.to_window(repeat.position), size, colour);
            sprite.rotation = p.arrow_rotation.to_radians();
            batch.push(&sprite);
        }
    }
    shift(batch, arrows, shake.body);
    let head_overlay = batch.len();
    head(batch, PieceLayers::Overlay);
    turn_piece_back(batch, head_overlay, style, &slider.head, time, layout);
    shift(batch, head_overlay, shake.head);

    let ball = ball_pose(
        slider,
        hit_sliders.visuals.path(slider),
        nested.visuals,
        live,
        nested.judgements,
        time,
    );
    push_ball(
        batch,
        layout,
        slider,
        pose.object_alpha,
        &ball,
        hit_sliders.ball,
        textures.sliders,
    );
}

/// Writes the follow circle and the ball of `slider` posed as `ball` in a slider of
/// `object_alpha`: the follow circle, then `sliderb-nd`, the ball and `sliderb-spec`
/// (additive). Only the ball turns along the path.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderBall.cs (load)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBall.cs (load, UpdateAfterChildren)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyFollowCircle.cs
fn push_ball(
    batch: &mut SpriteBatch,
    layout: &PlayfieldLayout,
    slider: &SliderVisual,
    object_alpha: f32,
    ball: &BallPose,
    style: BallStyle,
    textures: &SliderTextures,
) {
    let alpha = object_alpha * ball.container_alpha;
    if alpha <= 0.0 {
        return;
    }
    let centre = layout.to_window(ball.position);
    let scale = slider.head.scale * layout.scale();
    let sized = |t: &SkinSprite, scale: f32| Vec2::new(t.size.x * scale, t.size.y * scale);

    let follow_alpha = alpha * ball.follow_alpha;
    if follow_alpha > 0.0
        && let Some(t) = textures
            .follow
            .frame_at(ball.playback, textures.follow.frame_length)
    {
        let size = sized(t, scale * FOLLOW_CIRCLE_TEXTURE_SCALE * ball.follow_scale);
        batch.push(&centred(
            t,
            centre,
            size,
            tint(Color::WHITE, 1.0, follow_alpha),
        ));
    }

    let ball_alpha = alpha * ball.ball_alpha;
    let Some(frame) = textures.ball.frame_at(ball.playback, ball.frame_length) else {
        return;
    };
    if ball_alpha <= 0.0 {
        return;
    }
    if let Some(t) = &textures.ball_nd {
        batch.push(&centred(
            t,
            centre,
            sized(t, scale),
            tint(BALL_ND_COLOUR, 1.0, ball_alpha),
        ));
    }
    let colour = style.ball_colour(slider.head.colour);
    let mut sprite = centred(
        frame,
        centre,
        sized(frame, scale),
        tint(colour, 1.0, ball_alpha),
    );
    sprite.rotation = ball.rotation.to_radians();
    batch.push(&sprite);
    if let Some(t) = &textures.ball_spec {
        let mut sprite = centred(
            t,
            centre,
            sized(t, scale),
            tint(Color::WHITE, 1.0, ball_alpha),
        );
        sprite.blend = Blend::Additive;
        batch.push(&sprite);
    }
}
