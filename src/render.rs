//! The client half of the wire family: what a wire looks like, as geometry and colour.
//!
//! Upstream draws every wire in `WireNodeRenderer` (`FINDINGS.md`, read from the jar's source):
//! a ribbon hung between the two nodes it links, sagging on the jar's own catenary, in the
//! `WireType`'s RGB, and — for the festive wire — a string of small lights every third point.
//! This module is that description as arithmetic: no `wgpu`, no world. [`wire_quads`] (and
//! [`held_quads`], [`gauge_quads`]) turn it into the world-space quads of the mod render
//! pipeline, which `Hooks::submit_custom_geometry` hands to `WorldDrawContext::pipeline_quads`;
//! [`publish`] is what the level's tick pass fills, so the renderer draws the links the server
//! actually holds.
//!
//! The rules here are the jar's constants, not invented ones:
//!
//! - a wire hangs by `sin(-part * PI) * (HANG * distance / SMALL_CONNECTOR_MAX_LENGTH)`, with
//!   `HANG = 0.5` and the 16-block small connector length — `WireNodeRenderer.hang`;
//! - its cross-section is `0.025` blocks — the `0.025F` its two `wirePart` calls draw with;
//! - every other point is drawn at 70 % brightness — `wireVert`'s `cr *= 0.7F`;
//! - a connector's node sits `3/16` of a block out of its mounting face, a relay's `5/16` along
//!   its own axis plus `-1/16` down (`getNodeOffset` of each block entity);
//! - a festive wire's lights cycle red, green and blue every third point
//!   (`WireNodeRenderer.colors`, `index % 3 == 0`).

use std::sync::Mutex;

use mod_api::PipelineQuad;

/// A wire kind, as the four `WireType`s the jar can draw. The RGB is the jar's own
/// `getRed`/`getGreen`/`getBlue` (see `notes.md` § *The wire types*), so a festive wire is the
/// dark green 26/94/12 and not a colour of this port's choosing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireKind {
  /// `WireType.COPPER`: 256 transfer, low current.
  Copper,
  /// `WireType.GOLD`: 1024 transfer, high current.
  Gold,
  /// `WireType.ELECTRUM`: 8196 transfer, high current.
  Electrum,
  /// `WireType.FESTIVE`: 256 transfer, low current, and a string of lights.
  Festive,
}

impl WireKind {
  /// The jar's colour for this wire.
  pub fn rgb(self) -> [u8; 3] {
    match self {
      WireKind::Copper => [78, 37, 30],
      WireKind::Gold => [98, 83, 29],
      WireKind::Electrum => [88, 66, 37],
      WireKind::Festive => [26, 94, 12],
    }
  }

  /// Whether the wire carries the string of lights (`WireType.isFestive`).
  pub fn festive(self) -> bool {
    self == WireKind::Festive
  }
}

/// One wire as the renderer needs it: the world-space point each end attaches at, and its kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
  /// Where the wire leaves one block, in world coordinates.
  pub from: [f64; 3],
  /// Where it arrives at the other, in world coordinates.
  pub to: [f64; 3],
  /// Which wire it is.
  pub kind: WireKind,
  /// The block/sky light at each end, as the level pass read it. The renderer interpolates this
  /// along the wire the way the jar's `wirePart` does (`LightTexture` lightmap coordinates).
  pub light: Light,
}

/// The light a wire is drawn under: block and sky light at its two block ends.
///
/// `block[i]`/`sky[i]` are the raw 0..15 levels the level pass read with `getBrightness`, for the
/// wire's own block (`i = 0`) and its peer (`i = 1`). This is the data the jar's `wireRender`
/// reads before calling `wirePart`; the per-segment interpolation happens in the renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
  pub block: [i32; 2],
  pub sky: [i32; 2],
}

impl Light {
  /// Fully lit, for callers that have no level to read (and for the wire unit tests that pin
  /// geometry and colour independently of light).
  pub const BRIGHT: Light = Light {
    block: [15, 15],
    sky: [15, 15],
  };
}

/// The number of straight pieces a wire is drawn in (`WireNodeRenderer`'s `j < 24`).
pub const SEGMENTS: usize = 24;
/// The jar's sag constant (`WireNodeRenderer.HANG`).
pub const HANG: f32 = 0.5;
/// The small connector's length in blocks, the sag's divisor
/// (`CommonConfig.SMALL_CONNECTOR_MAX_LENGTH`, 16).
pub const MAX_LENGTH: f32 = 16.0;
/// Half the wire's cross-section: the jar draws `0.025F` across (`wirePart`'s `a`).
pub const HALF: f32 = 0.0125;
/// A festive light's half-size, in blocks: the jar's `SMALL_LIGHT` partial at its usual scale.
pub const LIGHT: f32 = 0.02;
/// The `y` a festive light hangs below its point (`WireNodeRenderer.LIGHT_Y_OFFSET`).
pub const LIGHT_Y_OFFSET: f32 = -0.03;
/// Beyond this many blocks a wire is not drawn: the connector's own 16-block reach is the
/// jar's limit, and a wire is never longer than the largest connector's reach.
const FAR: f32 = 64.0;

/// The wire links the client draws, and the dimension they belong to.
///
/// The server's level pass fills this once a tick ([`publish`]); the renderer only reads it. A
/// level handles its own wires, so a publish from another dimension replaces the set instead of
/// adding to it: only one level ticks in a single-player world, and the old dimension's wires
/// belong to a world the player left.
#[derive(Debug, Default)]
struct Cache {
  dimension: String,
  wires: Vec<Wire>,
}

impl Cache {
  /// Replace the set. `dimension` names the level the wires were read in (`minecraft:the_end`);
  /// a different one starts a new set.
  fn set(&mut self, dimension: &str, wires: Vec<Wire>) {
    if self.dimension != dimension {
      self.dimension.clear();
      self.dimension.push_str(dimension);
    }
    self.wires = wires;
  }
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
  dimension: String::new(),
  wires: Vec::new(),
});

/// Publish the wires the level's tick pass read, for the renderer. Called from a server hook, so
/// it may run on any thread; the lock is held only for the move.
pub fn publish(dimension: &str, wires: Vec<Wire>) {
  CACHE
    .lock()
    .expect("the wire render cache lock is held for one publish")
    .set(dimension, wires);
}

/// The wires to draw this frame.
pub fn wires() -> Vec<Wire> {
  CACHE
    .lock()
    .expect("the wire render cache lock is held for one read")
    .wires
    .clone()
}

/// The centre of a block, the point a node offsets from.
pub fn centre(pos: [i32; 3]) -> [f64; 3] {
  [
    f64::from(pos[0]) + 0.5,
    f64::from(pos[1]) + 0.5,
    f64::from(pos[2]) + 0.5,
  ]
}

// --- the accumulator's gauge -------------------------------------------------
//
// The jar draws the accumulator's fill as a needle on the `gauge.png` face of every horizontal
// side (`ModularAccumulatorRenderer.renderDial`, read from the audited jar in `probe-gauge.log`):
// `rotateXDegrees(-180 * fill)` about the dial's pivot, measured from the model's `dial.json`.
// This port's block models carry no gauge partial, so the fill was invisible. The needle is drawn
// by the **same** pipeline as the wires — one more vertex buffer in the existing `world_drawn`
// mixin — with a colour taken from the jar's gauge texture so a screenshot can count it instead
// of measuring a grey panel's brightness.

/// The needle's colour: the jar's `gauge.png` cyan (123, 213, 214), packed as the pipeline's
/// `0xAARRGGBB` vanilla-space colour so a frame can count the needle rather than the grey dial
/// it replaces.
pub const GAUGE_ARGB: u32 = 0xFF7B_D5D6;
/// Half the needle's width: `dial.json`'s y 5.5..6.5 is 1/16 of a block tall.
pub const NEEDLE_HALF: f64 = 0.5 / 16.0;
/// The needle's length: `dial.json`'s z 8..11.25 from the pivot at z 8.
pub const NEEDLE_LENGTH: f64 = 3.25 / 16.0;

/// The jar's needle angle, `rotateXDegrees(-180 * fill)`.
pub fn needle_angle_deg(fill: f32) -> f32 {
  -180.0 * fill
}

/// The fill a gauge answers: stored over capacity, clamped to the jar's 0..1 sweep (a docked
/// charge cannot turn the needle past full).
pub fn gauge_fill(stored: i32, capacity: i32) -> f32 {
  if capacity <= 0 {
    return 0.0;
  }
  (stored.clamp(0, capacity) as f32) / (capacity as f32)
}

/// One accumulator's gauge as the renderer needs it: its block position and the tower's fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
  pub pos: [i32; 3],
  pub fill: f32,
}

/// The gauges this client draws, and the dimension they belong to. Published by the level pass,
/// exactly as the wire set is; a different dimension replaces the set.
#[derive(Debug, Default)]
struct GaugeCache {
  dimension: String,
  gauges: Vec<Gauge>,
}

impl GaugeCache {
  fn set(&mut self, dimension: &str, gauges: Vec<Gauge>) {
    if self.dimension != dimension {
      self.dimension.clear();
      self.dimension.push_str(dimension);
    }
    self.gauges = gauges;
  }
}

static GAUGE_CACHE: Mutex<GaugeCache> = Mutex::new(GaugeCache {
  dimension: String::new(),
  gauges: Vec::new(),
});

/// Publish the gauges the level's pass read. Called from a server hook, so it may run on any
/// thread; the lock is held only for the move.
pub fn publish_gauges(dimension: &str, gauges: Vec<Gauge>) {
  GAUGE_CACHE
    .lock()
    .expect("the createaddition gauge cache lock is held for one publish")
    .set(dimension, gauges);
}

/// The gauges to draw this frame.
pub fn gauges() -> Vec<Gauge> {
  GAUGE_CACHE
    .lock()
    .expect("the createaddition gauge cache lock is held for one read")
    .gauges
    .clone()
}

// --- a wire being laid (the held-spool preview) --------------------------------
//
// Upstream's `WireNodeRenderer.render` draws a second wire when a loaded spool is held: from the
// selected connector's node to the player, in the spool's wire colour (`clientRenderHeldWire`).
// `WorldDrawn` carries the camera but no player, so the server level pass publishes the selection
// into this cache the way it publishes laid wires and gauges. `held_quads` reuses `push_wire`, so
// the preview gets the jar's catenary and the lightmap for free, and the existing wire pipeline
// and draw call need no second pipeline.

/// A wire being laid: from the player's feet anchor to the selected connector's node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldWire {
  /// Start: the player's feet plus half a block (upstream's `stack.translate(tx + .5, …)`).
  pub from: [f64; 3],
  /// End: the selected node's world position (`te.getNodeOffset(nodeIndex)`).
  pub to: [f64; 3],
  /// The wire kind of the spool that made the selection (`WireType` from its custom data).
  pub kind: WireKind,
  /// Block/sky light at the player's block (0) and the selected connector (1).
  pub light: Light,
}

#[derive(Debug, Default)]
struct HeldCache {
  dimension: String,
  held: Vec<HeldWire>,
}

impl HeldCache {
  fn set(&mut self, dimension: &str, held: Vec<HeldWire>) {
    if self.dimension != dimension {
      self.dimension.clear();
      self.dimension.push_str(dimension);
    }
    self.held = held;
  }
}

static HELD_CACHE: Mutex<HeldCache> = Mutex::new(HeldCache {
  dimension: String::new(),
  held: Vec::new(),
});

/// Publish the wire in progress the level's pass saw. Called from a server hook, so it may run on
/// any thread; the lock is held only for the move.
pub fn publish_held(dimension: &str, held: Vec<HeldWire>) {
  HELD_CACHE
    .lock()
    .expect("the createaddition held-wire cache lock is held for one publish")
    .set(dimension, held);
}

/// The wire being laid this frame, if any.
pub fn held() -> Vec<HeldWire> {
  HELD_CACHE
    .lock()
    .expect("the createaddition held-wire cache lock is held for one read")
    .held
    .clone()
}

/// The world position of a gauge needle's pivot on its east face (the jar's base direction,
/// rotated to the other three horizontal faces by the renderer).
pub fn needle_pivot(pos: [i32; 3]) -> [f64; 3] {
  let middle = centre(pos);
  // dial.json's `(16, 6, 8)` in sixteenths, plus the renderer's `width/2 - 0.375` face offset,
  // and `height - 0.5`: `(1.125, 0.375, 0.5)` relative to the block's lower north-west corner.
  [middle[0] + 0.625, middle[1] - 0.125, middle[2]]
}

/// The world position of the needle's tip on its east face at `fill`, before the four horizontal
/// rotations. The jar turns it `-180 * fill` degrees about the pivot, so empty points one way
/// along the face and full the opposite way — the flip a screenshot can measure.
pub fn needle_tip(pos: [i32; 3], fill: f32) -> [f64; 3] {
  let pivot = needle_pivot(pos);
  let along = rotate_x([0.0, 0.0, NEEDLE_LENGTH], needle_angle_deg(fill) as f64);
  add_f64(pivot, along)
}

/// A right-handed rotation about the block's vertical axis, in degrees.
fn rotate_y(point: [f64; 3], degrees: f64) -> [f64; 3] {
  let angle = degrees.to_radians();
  let (sin, cos) = angle.sin_cos();
  [
    point[0] * cos + point[2] * sin,
    point[1],
    -point[0] * sin + point[2] * cos,
  ]
}

/// A rotation about a horizontal face's normal (the model's x axis), in degrees — the jar's
/// `rotateXDegrees`.
fn rotate_x(point: [f64; 3], degrees: f64) -> [f64; 3] {
  let angle = degrees.to_radians();
  let (sin, cos) = angle.sin_cos();
  [
    point[0],
    point[1] * cos - point[2] * sin,
    point[1] * sin + point[2] * cos,
  ]
}

fn add_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
  [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
  [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A connector's node: `3/16` of a block out of the face it is mounted on
/// (`SmallConnectorBlockEntity.OFFSET_HEIGHT`, which the large one and the lamp share).
///
/// `facing` is the side of the block the connector is mounted against (the port's `facing`
/// property), so the node is on that side's face.
pub fn attach_connector(centre: [f64; 3], facing: [i32; 3]) -> [f64; 3] {
  const OUT: f64 = 3.0 / 16.0;
  [
    centre[0] + f64::from(facing[0]) * OUT,
    centre[1] + f64::from(facing[1]) * OUT,
    centre[2] + f64::from(facing[2]) * OUT,
  ]
}

/// A relay's node, as `RedstoneRelayBlockEntity.getNodeOffset` places its eight: `5/16` along
/// the relay's horizontal facing, `1/16` across it, and `1/16` below the block's centre (or the
/// vertical variant, which lies flat).
///
/// `facing` is the relay's `facing` property's normal, `vertical` its `vertical` bit, and
/// `input` which of its two ports (0–3 in, 4–7 out) this node belongs to.
pub fn attach_relay(centre: [f64; 3], facing: [i32; 3], vertical: bool, input: bool) -> [f64; 3] {
  let [x, _, z] = [i32_to_f64(facing[0]), 0.0, i32_to_f64(facing[2])];
  let (dx, dy, dz) = if vertical {
    // The jar's four vertical pairs, as `getNodeOffset` reads them:
    // north (out -5,-1 / in 5,-1), west (-1,5 / -1,-5), south (5,1 / -5,1), east (1,-5 / 1,5).
    let out = [(z * 5.0 + x) / 16.0, 0.0, (z - x * 5.0) / 16.0];
    let into = [(-z * 5.0 + x) / 16.0, 0.0, (z + x * 5.0) / 16.0];
    let pick = if input { into } else { out };
    (pick[0], pick[1], pick[2])
  } else {
    let side = if input { -1.0 } else { 1.0 };
    (x * 5.0 / 16.0 * side, -1.0 / 16.0, z * 5.0 / 16.0 * side)
  };
  [centre[0] + dx, centre[1] + dy, centre[2] + dz]
}

fn i32_to_f64(value: i32) -> f64 {
  f64::from(value)
}

/// The jar's sag at `part` of the way along a wire `distance` blocks long
/// (`WireNodeRenderer.hang`).
pub fn hang(part: f32, distance: f32) -> f32 {
  (-part * std::f32::consts::PI).sin() * (HANG * distance / MAX_LENGTH)
}

/// The point `part` of the way along `delta` from its start, sagging as the jar's does: the
/// catenary term grows from the lower of the two ends, as `wireVert`'s `catenaryScalar` has it.
fn along(delta: [f32; 3], part: f32, distance: f32) -> [f32; 3] {
  let up = delta[1];
  let catenary = if up > 0.0 {
    up * part * part
  } else {
    up - up * (1.0 - part) * (1.0 - part)
  };
  [
    delta[0] * part,
    catenary + hang(part, distance),
    delta[2] * part,
  ]
}

/// The quads one wire draws: its tube of four sides, plus a festive wire's string of lights.
fn push_wire(out: &mut Vec<PipelineQuad>, wire: &Wire) {
  let delta = [
    (wire.to[0] - wire.from[0]) as f32,
    (wire.to[1] - wire.from[1]) as f32,
    (wire.to[2] - wire.from[2]) as f32,
  ];
  let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
  if !(0.01..=FAR).contains(&distance) {
    return;
  }
  // A tube's cross-section: across the wire horizontally, and up. A vertical wire has no
  // horizontal direction, so its cross-section is taken in the x/z plane instead (the jar
  // branches on the same condition).
  let horizontal = (delta[0] * delta[0] + delta[2] * delta[2]).sqrt();
  let side = if horizontal > 1e-4 {
    let scale = HALF / horizontal;
    [-delta[2] * scale, 0.0, delta[0] * scale]
  } else {
    [HALF, 0.0, 0.0]
  };
  let up = [0.0, HALF, 0.0];
  let outline = [side, up, neg(side), neg(up)];
  let base = argb(wire.kind.rgb());
  // The per-corner brightness: the jar's alternating 0.7 shade times its lightmap factor.
  // `PipelineQuad` carries one colour for all four corners, so the factor travels in `uv.y`
  // and the shader multiplies it in; the quad's colour is the wire type's RGB alone.
  let mut previous: Option<([f64; 3], f32)> = None;
  for step in 0..=SEGMENTS {
    let part = step as f32 / SEGMENTS as f32;
    let offset = along(delta, part, distance);
    let point = [
      wire.from[0] + f64::from(offset[0]),
      wire.from[1] + f64::from(offset[1]),
      wire.from[2] + f64::from(offset[2]),
    ];
    let shade = if step % 2 == 0 { 0.7 } else { 1.0 };
    // The jar's `wirePart` reads the interpolated lightmap coordinate at every piece and gives it
    // to `wireVert`/`setLight`. Here the same per-piece light scales the corner: a wire in the
    // dark keeps the jar's hue but loses brightness.
    let lit = segment_light(wire.light, part);
    let factor = shade * lit;
    if let Some((last, last_factor)) = previous {
      for index in 0..4 {
        let a = add_f64(last, f64_corner(outline[index]));
        let b = add_f64(last, f64_corner(outline[(index + 1) % 4]));
        let c = add_f64(point, f64_corner(outline[(index + 1) % 4]));
        let d = add_f64(point, f64_corner(outline[index]));
        push_quad(
          out,
          [a, b, c, d],
          [last_factor, last_factor, factor, factor],
          base,
        );
      }
    }
    previous = Some((point, factor));
    if wire.kind.festive() {
      push_light(out, wire.from, delta, distance, step, lit);
    }
  }
}

/// A festive wire's light at `step`, every third point as `WireNodeRenderer.wirePart` draws them
/// (`index % 3 == 0`, the last point excepted), in the jar's red/green/blue cycle.
fn push_light(
  out: &mut Vec<PipelineQuad>,
  start: [f64; 3],
  delta: [f32; 3],
  distance: f32,
  step: usize,
  lit: f32,
) {
  const COLOURS: [[u8; 3]; 3] = [[255, 0, 0], [0, 255, 0], [0, 0, 255]];
  if step == 0 || step == SEGMENTS || !step.is_multiple_of(3) {
    return;
  }
  let main = delta[0] + delta[1] + delta[2] > 0.0;
  let cycle = (step / 3) % 3;
  let rgb = COLOURS[if main { 2 - cycle } else { cycle }];
  // The jar's festive `lights()` path is handed the same endpoint light values (`javap` 1059–1061),
  // so a light string dims with the wire it hangs on; the factor is the corner channel again.
  let part = step as f32 / SEGMENTS as f32;
  let offset = along(delta, part, distance);
  let point = [
    start[0] + f64::from(offset[0]),
    start[1] + f64::from(offset[1]) + f64::from(LIGHT_Y_OFFSET),
    start[2] + f64::from(offset[2]),
  ];
  // Two crossed quads: a dot that shows from either side of the wire, as a small partial does.
  let planes = [
    ([LIGHT, 0.0, 0.0], [0.0, LIGHT, 0.0]),
    ([0.0, 0.0, LIGHT], [0.0, LIGHT, 0.0]),
  ];
  for (first, second) in planes {
    let first = f64_corner(first);
    let second = f64_corner(second);
    let corners = [
      add_f64(point, add_f64(first, second)),
      add_f64(point, sub_f64(first, second)),
      add_f64(point, neg_f64(add_f64(first, second))),
      add_f64(point, sub_f64(second, first)),
    ];
    push_quad(out, corners, [lit; 4], argb(rgb));
  }
}

/// Submit one quad: `corners` in world space, one brightness factor per corner (interpolated
/// into `uv.y` by the shader), and the quad's `0xAARRGGBB` colour.
fn push_quad(out: &mut Vec<PipelineQuad>, corners: [[f64; 3]; 4], factors: [f32; 4], color: u32) {
  let uv = [
    [0.0, factors[0]],
    [0.0, factors[1]],
    [0.0, factors[2]],
    [0.0, factors[3]],
  ];
  out.push(PipelineQuad::new(corners, uv, color));
}

/// A light level's denominator scalar: the jar's `getBrightness` uses `f = level / 15`.
const LIGHT_LEVELS: f32 = 15.0;

/// The jar's `Mth.lerp(part, from, to)` narrowed to an `int` by `f2i` — exactly what
/// `WireNodeRenderer.wirePart` does for both light layers at each of its 24 pieces.
pub fn light_lerp(part: f32, from: i32, to: i32) -> i32 {
  (from as f32 + part * (to as f32 - from as f32)) as i32
}

/// The jar's `LightTexture.pack(block, sky)`: block light shifted 4, sky light shifted 20
/// (the 1.21.1 client's `LightTexture.pack`, read from its bytecode as `a(int, int)`).
pub fn light_pack(block: i32, sky: i32) -> u32 {
  ((block as u32) << 4) | ((sky as u32) << 20)
}

/// Vanilla's `LightTexture.getBrightness(dimensionType, level)` for a dimension with ambient
/// light 0 (the End, where the wire rig lives): `f = level / 15`, `f / (4 - 3f)`, lerped to 1.
/// This is the curve the lightmap texture samples; it is not a screenshot-guessed dim factor.
pub fn light_brightness(level: i32) -> f32 {
  let f = (level.clamp(0, 15) as f32) / LIGHT_LEVELS;
  f / (4.0 - 3.0 * f)
}

/// The brightness of one lightmap texel, from the packed block/sky light: block and sky
/// contributions added as `LightTexture` fills the texture, clamped, then the texture's gamma
/// (`notGamma = 1 - (1-v)^3`) and its 0.04 lerp to the 0.75 grey floor. A stride toward the
/// jar's own lightmap, expressed as a scalar the wire shader can multiply into its colour.
pub fn lightmap_factor(packed: u32) -> f32 {
  let block = ((packed >> 4) & 0xffff) as i32;
  let sky = ((packed >> 20) & 0xffff) as i32;
  // `LightTexture` fills the texel with the block-light colour plus the sky-light colour, then
  // clamps it to one. Both curves come from `getBrightness` above. No-sky dimensions (End/Nether)
  // have sky factor 0, which the level pass expresses by publishing a zero sky level.
  let combined = (light_brightness(block) + light_brightness(sky)).min(1.0);
  // The texture's `notGamma` (`1 - (1-v)^3`), then its 0.04 lerp toward the 0.75 grey floor: even
  // at zero light a texel keeps a faint value, which is why a dark wire is dim rather than absent.
  let gamma = 1.0 - (1.0 - combined).powi(3);
  (gamma * 0.96 + 0.03).min(1.0)
}

/// The dimming a wire vertex at `part` of its span gets: interpolate each light layer exactly as
/// the jar does, pack it as the jar does, then read its lightmap brightness.
pub fn segment_light(light: Light, part: f32) -> f32 {
  let block = light_lerp(part, light.block[0], light.block[1]);
  let sky = light_lerp(part, light.sky[0], light.sky[1]);
  lightmap_factor(light_pack(block, sky))
}

fn f64_corner(corner: [f32; 3]) -> [f64; 3] {
  [
    f64::from(corner[0]),
    f64::from(corner[1]),
    f64::from(corner[2]),
  ]
}

fn neg(a: [f32; 3]) -> [f32; 3] {
  [-a[0], -a[1], -a[2]]
}

fn neg_f64(a: [f64; 3]) -> [f64; 3] {
  [-a[0], -a[1], -a[2]]
}

// --- the pipeline submission -------------------------------------------------
//
// The mod render pipeline (`Hooks::register_render_pipelines`) draws these quads:
// `WorldDrawContext::pipeline_quads` takes world-space corners, one colour per quad and one
// texture coordinate per corner, and its shader interpolates the corners. The wire's per-corner
// brightness (the jar's alternating 0.7 shade times its lightmap factor) therefore travels in
// `uv.y`, and the quad's colour is the wire type's own RGB: the shader returns
// `color.rgb * uv.y`, which is exactly the per-vertex product the old vertex colours carried.

/// The packed `0xAARRGGBB` colour of an opaque RGB, in vanilla's space (the engine converts it
/// to linear light for the shader and back for the frame).
pub fn argb(rgb: [u8; 3]) -> u32 {
  0xFF00_0000 | (u32::from(rgb[0]) << 16) | (u32::from(rgb[1]) << 8) | u32::from(rgb[2])
}

/// The quads the laid wires draw this frame, in world space.
pub fn wire_quads(wires: &[Wire]) -> Vec<PipelineQuad> {
  let mut quads = Vec::new();
  for wire in wires {
    push_wire(&mut quads, wire);
  }
  quads
}

/// The quads the held spool's preview draws this frame, in world space: the same `push_wire` as
/// a laid wire, so the catenary, the 0.7 alternating shade and the lightmap are the jar's, and
/// the festive wire keeps its string of lights.
pub fn held_quads(held: &[HeldWire]) -> Vec<PipelineQuad> {
  let mut quads = Vec::new();
  for preview in held {
    push_wire(
      &mut quads,
      &Wire {
        from: preview.from,
        to: preview.to,
        kind: preview.kind,
        light: preview.light,
      },
    );
  }
  quads
}

/// The quads the accumulator gauges draw this frame, in world space. `camera` picks the faces
/// that look at it.
pub fn gauge_quads(gauges: &[Gauge], camera: [f64; 3]) -> Vec<PipelineQuad> {
  let mut quads = Vec::new();
  for gauge in gauges {
    push_gauge(&mut quads, gauge, camera);
  }
  quads
}

/// One gauge's needle: a quad on each horizontal face that looks at `camera`, rotated from the
/// jar's pivot by `-180 * fill`.
fn push_gauge(out: &mut Vec<PipelineQuad>, gauge: &Gauge, camera: [f64; 3]) {
  let middle = centre(gauge.pos);
  let angle = needle_angle_deg(gauge.fill) as f64;
  let pivot = needle_pivot(gauge.pos);
  let tip = needle_tip(gauge.pos, gauge.fill);
  let across = rotate_y(rotate_x([0.0, NEEDLE_HALF, 0.0], angle), 0.0);
  for face in [0.0, 90.0, 180.0, 270.0] {
    // The jar draws a gauge on all four horizontal faces and the block hides the two on the far
    // side. This pass has no block model to occlude them, so skip a face whose normal points
    // away from the camera: drawing both a near and a far needle would cancel the fill's flip.
    let toward = [
      camera[0] - middle[0],
      camera[1] - middle[1],
      camera[2] - middle[2],
    ];
    let normal = rotate_y([1.0, 0.0, 0.0], face);
    if toward[0] * normal[0] + toward[1] * normal[1] + toward[2] * normal[2] <= 1e-9 {
      continue;
    }
    let at = add_f64(middle, rotate_y(sub_f64(pivot, middle), face));
    let along = rotate_y(sub_f64(tip, pivot), face);
    let side = rotate_y(across, face);
    let corners = [
      sub_f64(at, side),
      add_f64(at, side),
      add_f64(add_f64(at, along), side),
      add_f64(at, sub_f64(along, side)),
    ];
    // The needle is drawn at full brightness: the lightmap is the wire's channel, not its.
    push_quad(out, corners, [1.0; 4], GAUGE_ARGB);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn wire(from: [f64; 3], to: [f64; 3], kind: WireKind) -> Wire {
    Wire {
      from,
      to,
      kind,
      light: Light::BRIGHT,
    }
  }

  #[test]
  fn a_vertical_wire_is_drawn_without_a_division_by_zero() {
    // `WireNodeRenderer.wireRender` divides by `fastInvSqrt(x*x + z*z)`; a wire straight up has
    // none, and the jar branches on `|x| + |z| < |y|`. Every coordinate must stay finite.
    let quads = wire_quads(&[wire([0.0, 0.0, 0.0], [0.0, 4.0, 0.0], WireKind::Electrum)]);
    assert!(!quads.is_empty(), "a vertical wire draws");
    for corner in corners(&quads) {
      assert!(corner.iter().all(|c| c.is_finite()), "{corner:?}");
    }
  }

  #[test]
  fn a_festive_wire_carries_its_string_of_lights_and_the_others_do_not() {
    let festive = wire_quads(&[wire([0.0, 0.0, 0.0], [12.0, 0.0, 0.0], WireKind::Festive)]);
    let copper = wire_quads(&[wire([0.0, 0.0, 0.0], [12.0, 0.0, 0.0], WireKind::Copper)]);
    assert!(
      festive.len() > copper.len() + 10,
      "a festive wire draws its lights ({} quads against copper's {})",
      festive.len(),
      copper.len()
    );
    // The lights are the jar's red, green and blue, at the fully lit wire's brightness.
    let lit = lightmap_factor(light_pack(15, 15));
    for wanted in [argb([255, 0, 0]), argb([0, 255, 0]), argb([0, 0, 255])] {
      assert!(
        festive
          .iter()
          .any(|q| q.color == wanted && q.uv.iter().all(|uv| uv[1] == lit)),
        "the string of lights has a {wanted:#X} one"
      );
      assert!(
        !copper.iter().any(|q| q.color == wanted),
        "a copper wire carries no lights"
      );
    }
  }

  #[test]
  fn a_connectors_node_is_three_sixteenths_out_of_its_mounting_face() {
    // `SmallConnectorBlockEntity.OFFSET_HEIGHT = 3` and its four horizontal offsets.
    let centre = centre([10, 64, 0]);
    assert_eq!(
      attach_connector(centre, [0, 0, -1]),
      [10.5, 64.5, -3.0 / 16.0 + 0.5]
    );
    assert_eq!(
      attach_connector(centre, [0, 0, 1]),
      [10.5, 64.5, 3.0 / 16.0 + 0.5]
    );
    assert_eq!(
      attach_connector(centre, [-1, 0, 0]),
      [10.5 - 3.0 / 16.0, 64.5, 0.5]
    );
    assert_eq!(
      attach_connector(centre, [1, 0, 0]),
      [10.5 + 3.0 / 16.0, 64.5, 0.5]
    );
    assert_eq!(
      attach_connector(centre, [0, -1, 0]),
      [10.5, 64.5 - 3.0 / 16.0, 0.5]
    );
    assert_eq!(
      attach_connector(centre, [0, 1, 0]),
      [10.5, 64.5 + 3.0 / 16.0, 0.5]
    );
  }

  #[test]
  fn a_relays_eight_nodes_are_where_redstone_relay_block_entity_puts_them() {
    // The jar's table, verbatim: `OFFSET_*` (horizontal), `IN_VERTICAL_OFFSET_*`,
    // `OUT_VERTICAL_OFFSET_*`, all in sixteenths.
    let centre = [0.0, 0.0, 0.0];
    type Case = ([i32; 3], bool, [f64; 3], [f64; 3]);
    let cases: [Case; 4] = [
      // facing, vertical, input, output
      ([0, 0, -1], false, [0.0, -1.0, 5.0], [0.0, -1.0, -5.0]),
      ([1, 0, 0], false, [-5.0, -1.0, 0.0], [5.0, -1.0, 0.0]),
      ([0, 0, 1], false, [0.0, -1.0, -5.0], [0.0, -1.0, 5.0]),
      ([-1, 0, 0], false, [5.0, -1.0, 0.0], [-5.0, -1.0, 0.0]),
    ];
    for (facing, vertical, input, output) in cases {
      let got_in = attach_relay(centre, facing, vertical, true);
      let got_out = attach_relay(centre, facing, vertical, false);
      assert_eq!(
        got_in,
        [input[0] / 16.0, input[1] / 16.0, input[2] / 16.0],
        "{facing:?} in"
      );
      assert_eq!(
        got_out,
        [output[0] / 16.0, output[1] / 16.0, output[2] / 16.0],
        "{facing:?} out"
      );
    }
    let verticals: [([i32; 3], [f64; 3], [f64; 3]); 4] = [
      ([0, 0, -1], [5.0, 0.0, -1.0], [-5.0, 0.0, -1.0]),
      ([-1, 0, 0], [-1.0, 0.0, -5.0], [-1.0, 0.0, 5.0]),
      ([0, 0, 1], [-5.0, 0.0, 1.0], [5.0, 0.0, 1.0]),
      ([1, 0, 0], [1.0, 0.0, 5.0], [1.0, 0.0, -5.0]),
    ];
    for (facing, input, output) in verticals {
      let got_in = attach_relay(centre, facing, true, true);
      let got_out = attach_relay(centre, facing, true, false);
      assert_eq!(
        got_in,
        [input[0] / 16.0, input[1] / 16.0, input[2] / 16.0],
        "vertical {facing:?} in"
      );
      assert_eq!(
        got_out,
        [output[0] / 16.0, output[1] / 16.0, output[2] / 16.0],
        "vertical {facing:?} out"
      );
    }
  }

  #[test]
  fn a_wire_leaves_the_client_cache_when_the_level_it_belongs_to_changes() {
    let mut cache = Cache::default();
    let end = wire([0.0; 3], [1.0, 0.0, 0.0], WireKind::Copper);
    cache.set("minecraft:overworld", vec![end]);
    assert_eq!(cache.wires.len(), 1);
    // The same level replaces its set (a wire taken out does not linger).
    cache.set("minecraft:overworld", vec![]);
    assert!(cache.wires.is_empty());
    assert_eq!(cache.dimension, "minecraft:overworld");
    // Another level starts its own set, so the left dimension's wires are not drawn in it.
    let other = wire([0.0; 3], [0.0, 0.0, 1.0], WireKind::Gold);
    cache.set("minecraft:the_end", vec![other]);
    assert_eq!(cache.wires, vec![other]);
    assert_eq!(cache.dimension, "minecraft:the_end");
  }

  #[test]
  fn the_needle_angle_is_the_jars_minus_one_eighty_times_the_fill() {
    // `ModularAccumulatorRenderer.renderDial`: `rotateXDegrees(-180.0F * gauge.getValue(partial))`.
    assert!((needle_angle_deg(0.0) - 0.0).abs() < 1e-5);
    assert!(
      (needle_angle_deg(0.5) + 90.0).abs() < 1e-5,
      "half full turns the needle ninety degrees: {}",
      needle_angle_deg(0.5)
    );
    assert!(
      (needle_angle_deg(1.0) + 180.0).abs() < 1e-5,
      "full turns it the whole half circle: {}",
      needle_angle_deg(1.0)
    );
  }

  #[test]
  fn a_gauges_fill_is_stored_over_capacity_and_clamped() {
    assert_eq!(gauge_fill(0, 2_000_000), 0.0);
    assert_eq!(gauge_fill(1_000_000, 2_000_000), 0.5);
    assert_eq!(gauge_fill(2_000_000, 2_000_000), 1.0);
    assert_eq!(
      gauge_fill(3_000_000, 2_000_000),
      1.0,
      "a docked charge is still full"
    );
    assert_eq!(
      gauge_fill(7, 0),
      0.0,
      "a zero-capacity gauge does not divide by zero"
    );
  }

  #[test]
  fn a_gauge_needle_points_the_opposite_way_when_full() {
    // On the jar's base (east) face the needle reaches z 8..11.25 from its pivot at z 8, so an
    // empty gauge's tip is 3.25/16 of a block to one side of the pivot and a full one's is that
    // far to the other — the flip the screenshot leg counts. (Averaging all four faces would
    // cancel, since the jar draws one on each side.)
    let pivot = needle_pivot([0, 0, 0]);
    let empty = needle_tip([0, 0, 0], 0.0);
    let full = needle_tip([0, 0, 0], 1.0);
    assert!(
      (empty[2] - pivot[2] - NEEDLE_LENGTH).abs() < 1e-9,
      "empty points along +z: {empty:?} from {pivot:?}"
    );
    assert!(
      (pivot[2] - full[2] - NEEDLE_LENGTH).abs() < 1e-9,
      "full points along -z: {full:?} from {pivot:?}"
    );
    assert!(empty[2] - full[2] > 2.0 * NEEDLE_LENGTH - 1e-9);
  }

  #[test]
  fn a_gauges_needle_quad_is_the_jars_rectangle_from_the_pivot() {
    // The needle is dial.json's box: 3.25/16 long from the pivot and 1/16 wide. The engine fans a
    // quad as (0,1,2) + (0,2,3), so its four corners must be one cycle around that rectangle, and
    // the centroid of a rectangle is the midpoint of the pivot-to-tip segment. A fourth corner
    // taken on the wrong side of the pivot makes the two triangles overlap into a wedge twice as
    // long whose centroid is pivot + side/2 instead.
    let pos = [4, 64, 9];
    let middle = centre(pos);
    // Straight east of the block: only the east face looks at this camera, so the quad's pivot
    // and tip are the unrotated ones.
    let camera = [middle[0] + 4.0, middle[1], middle[2]];
    let quads = gauge_quads(&[Gauge { pos, fill: 0.0 }], camera);
    assert_eq!(
      quads.len(),
      1,
      "only the east face looks at a camera due east"
    );
    let pivot = needle_pivot(pos);
    let tip = needle_tip(pos, 0.0);
    let along = sub_f64(tip, pivot);
    let centroid = quads[0]
      .corners
      .iter()
      .fold([0.0; 3], |sum, corner| add_f64(sum, *corner))
      .map(|value| value / 4.0);
    let expected = add_f64(pivot, [along[0] / 2.0, along[1] / 2.0, along[2] / 2.0]);
    for axis in 0..3 {
      assert!(
        (centroid[axis] - expected[axis]).abs() < 1e-9,
        "the needle quad's centroid is {centroid:?}, not the midpoint of pivot {pivot:?} and \
         tip {tip:?}"
      );
    }
  }

  #[test]
  fn the_jars_lightmap_packs_and_interpolates_block_and_sky_light() {
    // `WireNodeRenderer.wirePart`: `Mth.lerp(part, start, end)` narrowed by `f2i`, then
    // `LightTexture.pack(block, sky) = (block << 4) | (sky << 20)`.
    assert_eq!(light_lerp(0.0, 0, 15), 0);
    assert_eq!(light_lerp(1.0, 0, 15), 15);
    assert_eq!(
      light_lerp(0.5, 0, 15),
      7,
      "Mth.lerp(0.5, 0, 15) is 7.5, floored"
    );
    assert_eq!(light_pack(7, 3), (7 << 4) | (3 << 20));
  }

  #[test]
  fn the_lightmap_brightness_follows_the_jars_get_brightness_curve() {
    // `LightTexture.getBrightness`: f = level/15, f/(4-3f), lerped from ambient 0 to 1.
    assert_eq!(light_brightness(0), 0.0);
    assert_eq!(light_brightness(15), 1.0);
    let mid = light_brightness(7);
    assert!(
      (mid - (7.0 / 15.0) / (4.0 - 3.0 * 7.0 / 15.0)).abs() < 1e-6,
      "light 7 must read the jar's curve, got {mid}"
    );
    assert!(
      (0..15).all(|l| light_brightness(l) < light_brightness(l + 1)),
      "the curve is monotonic in the light level"
    );
  }

  #[test]
  fn a_gauge_cache_replaces_the_previous_levels_gauges() {
    let mut cache = GaugeCache::default();
    cache.set(
      "minecraft:overworld",
      vec![Gauge {
        pos: [0, 0, 0],
        fill: 0.5,
      }],
    );
    assert_eq!(cache.gauges.len(), 1);
    cache.set("minecraft:overworld", vec![]);
    assert!(cache.gauges.is_empty());
    cache.set(
      "minecraft:the_end",
      vec![Gauge {
        pos: [1, 2, 3],
        fill: 1.0,
      }],
    );
    assert_eq!(
      cache.gauges,
      vec![Gauge {
        pos: [1, 2, 3],
        fill: 1.0
      }]
    );
    assert_eq!(cache.dimension, "minecraft:the_end");
  }

  /// The held-spool preview: a selection must draw a wire to the player's hand, and no selection
  /// must draw nothing. These were written against the stubbed `held_quads` (which returned no
  /// quads) and watched fail before the geometry was implemented.
  fn held_rig() -> HeldWire {
    HeldWire {
      from: [10.0, 1.5, 3.0],
      to: [8.0, 1.5, 0.0],
      kind: WireKind::Festive,
      light: Light {
        block: [15, 15],
        sky: [0, 0],
      },
    }
  }

  // --- the pipeline submission (the wire family's whole draw) ------------------

  /// Every corner of `quads`, for the geometry assertions.
  fn corners(quads: &[mod_api::PipelineQuad]) -> Vec<[f64; 3]> {
    quads.iter().flat_map(|quad| quad.corners).collect()
  }

  #[test]
  fn a_wire_draws_world_space_quads_in_its_wire_types_colour() {
    let from = [10.0, 64.5, -3.0];
    let to = [14.0, 64.5, -3.0];
    let quads = wire_quads(&[wire(from, to, WireKind::Copper)]);
    assert!(
      !quads.is_empty(),
      "a laid wire must submit at least one pipeline quad"
    );
    for quad in &quads {
      assert_eq!(
        quad.color,
        argb(WireKind::Copper.rgb()),
        "the quad colour is the copper wire's own ARGB"
      );
      for corner in quad.corners {
        assert!(
          (from[0] - HALF as f64 - 1e-6..=to[0] + HALF as f64 + 1e-6).contains(&corner[0]),
          "corners are world space along the wire's span: {corner:?}"
        );
        assert!(
          (from[1] - 1.0..=from[1] + 1.0).contains(&corner[1]),
          "a horizontal wire stays within its sag of the endpoints: {corner:?}"
        );
        assert!(
          (from[2] - HALF as f64 - 1e-6..=from[2] + HALF as f64 + 1e-6).contains(&corner[2]),
          "the cross-section is half a wire wide: {corner:?}"
        );
      }
    }
  }

  #[test]
  fn the_wire_quads_keep_the_jars_catenary() {
    // A horizontal four-block wire: the midpoint's midline is the jar's `hang(0.5, 4)` =
    // sin(-PI/2) * (0.5 * 4 / 16) = -0.0625, below the straight line (y = 0).
    let quads = wire_quads(&[wire([0.0, 0.0, 0.0], [4.0, 0.0, 0.0], WireKind::Gold)]);
    let lowest = corners(&quads)
      .iter()
      .map(|corner| corner[1])
      .fold(f64::INFINITY, f64::min);
    // The lowest corner of the mid ring is the midline minus the cross-section's half.
    let midline = lowest + f64::from(HALF);
    let jar = f64::from(hang(0.5, 4.0));
    assert!(
      (midline - jar).abs() < 0.01,
      "the wire's midline sags to {midline}, the jar's catenary to {jar}"
    );
    assert!(midline < -0.05, "a four-block wire sags by about 0.06");
  }

  #[test]
  fn the_lightmap_factor_travels_per_corner_in_the_uv_channel() {
    let lit = wire_quads(&[wire([0.0, 0.0, 0.0], [4.0, 0.0, 0.0], WireKind::Copper)]);
    let mut dark_wire = wire([0.0, 0.0, 0.0], [4.0, 0.0, 0.0], WireKind::Copper);
    dark_wire.light = Light {
      block: [0, 0],
      sky: [0, 0],
    };
    let dark = wire_quads(&[dark_wire]);
    let mean_uv = |quads: &[mod_api::PipelineQuad]| -> f32 {
      let values: Vec<f32> = quads
        .iter()
        .flat_map(|quad| quad.uv)
        .map(|uv| uv[1])
        .collect();
      values.iter().sum::<f32>() / values.len() as f32
    };
    let lit_mean = mean_uv(&lit);
    let dark_mean = mean_uv(&dark);
    assert!(
      (0.001..=0.5).contains(&dark_mean),
      "a lightless wire keeps the lightmap's faint grey floor: {dark_mean}"
    );
    assert!(
      dark_mean < lit_mean * 0.5,
      "a wire in the dark must be much dimmer: dark {dark_mean}, lit {lit_mean}"
    );
    assert!(
      lit
        .iter()
        .flat_map(|quad| quad.uv)
        .all(|uv| (0.0..=1.0).contains(&uv[1])),
      "every corner's factor is a normalised brightness"
    );
  }

  #[test]
  fn a_gauge_submits_world_space_quads_only_on_the_faces_that_look_at_the_camera() {
    let middle = centre([4, 64, 9]);
    let camera = [middle[0] + 4.0, middle[1] + 1.0, middle[2] + 1.0];
    let quads = gauge_quads(
      &[Gauge {
        pos: [4, 64, 9],
        fill: 0.25,
      }],
      camera,
    );
    assert_eq!(
      quads.len(),
      2,
      "the east and south faces look at this camera; the far two are hidden by the block: {}",
      quads.len()
    );
    for quad in &quads {
      assert_eq!(quad.color, GAUGE_ARGB, "the needle is the gauge's cyan");
      assert!(
        quad.uv.iter().all(|uv| uv[1] == 1.0),
        "the needle is drawn at full brightness; the lightmap is the wire's channel"
      );
      for corner in quad.corners {
        assert!(
          (middle[0] - 2.0..=middle[0] + 2.0).contains(&corner[0])
            && (middle[1] - 2.0..=middle[1] + 2.0).contains(&corner[1])
            && (middle[2] - 2.0..=middle[2] + 2.0).contains(&corner[2]),
          "the needle is on its own block, not camera-relative: {corner:?}"
        );
      }
    }
  }

  #[test]
  fn a_pending_selection_submits_a_preview_wire_and_none_submits_nothing() {
    let quads = held_quads(&[held_rig()]);
    assert!(
      !quads.is_empty(),
      "a held spool's selection must submit a preview wire"
    );
    assert!(
      quads
        .iter()
        .any(|quad| quad.color == argb(WireKind::Festive.rgb())),
      "the preview keeps the festive wire's own colour"
    );
    assert!(
      held_quads(&[]).is_empty(),
      "with no selection there is no held wire to draw"
    );
  }
}
