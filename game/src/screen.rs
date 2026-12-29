//! The disc's own menu scenes: flat panels in space, with their pictures, places and motions. A screen is 64 x 48 units
//! around its middle, seen from in front.
use crate::model::Model;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec2, Vec3};
use kumite_sdk::{self as sdk, Align, Draw, Row};
use std::collections::HashMap;

pub type Color = [u8; 4];
pub const HALF: Vec2 = Vec2::new(32., 24.);

/// The window: its middle, how many points a unit has, and how much farther than 4:3 it reaches.
pub struct Canvas {
    middle: Vec2,
    pub unit: f32,
    pub more: Vec2,
    pub list: Vec<Draw>,
}

impl Canvas {
    pub fn new([w, h]: [f32; 2]) -> Self {
        let window = Vec2::new(w.max(1.), h.max(1.));
        let unit = (window / HALF / 2.).min_element();
        Self { middle: window / 2., unit, more: window / HALF / 2. / unit, list: vec![] }
    }
    fn at(&self, p: Vec2) -> [f32; 2] {
        (self.middle + Vec2::new(p.x, -p.y) * self.unit).into()
    }
    /// Left, top, width, height; up is positive.
    fn area(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [x, y] = self.at(Vec2::new(x, y));
        [x, y, w * self.unit, h * self.unit]
    }
    pub fn rect(&mut self, at: [f32; 4], color: Color) {
        self.list.push(Draw::Rect { at: self.area(at), round: 0., color });
    }
    pub fn frame(&mut self, at: [f32; 4], width: f32, color: Color) {
        self.list.push(Draw::Frame { at: self.area(at), round: 0., width: width * self.unit, color });
    }
    pub fn image(&mut self, texture: u32, at: [f32; 4], from: [f32; 4], tint: Color) {
        self.list.push(Draw::Image { texture, at: self.area(at), from, tint });
    }
    pub fn all(&self) -> [f32; 4] {
        let half = HALF * self.more;
        [-half.x, half.y, 2. * half.x, 2. * half.y]
    }
    /// Darkness beside a television's screen, for pictures that end at its edge.
    pub fn sides(&mut self) {
        let [x, y, w, h] = self.all();
        let beside = -HALF.x - x;
        for k in 0..=16 {
            let (wide, dark) = if k < 16 { (0.25, [0, 0, 0, 15 * k]) } else { (beside, [0, 0, 0, 255]) };
            let from = if k < 16 { -HALF.x + 0.25 * f32::from(15 - k) } else { x };
            if beside > 0.1 {
                self.rect([from, y, wide, h], dark);
                self.rect([x + w - (from - x) - wide, y, wide, h], dark);
            }
        }
    }
    /// With a dark edge, to be read on anything. `at` is the line's middle.
    pub fn text(&mut self, at: [f32; 2], size: f32, text: &str, color: Color, align: Align) {
        for (by, color) in [(0.12, [0, 0, 0, color[3]]), (0., color)] {
            let at = self.at(Vec2::from(at) + Vec2::new(by, -by));
            let size = size * self.unit;
            self.list.push(Draw::Text { text: text.into(), at, size, align, row: Row::Middle, mono: false, color });
        }
    }
}

struct Panel {
    name: String,
    node: usize,
    bind: Mat4,
    /// Of its picture's left top, right top, right bottom and left bottom.
    corners: [Vec3; 4],
    from: [f32; 4],
    texture: u32,
}

/// How a panel is shown other than the scene has it.
pub struct Look {
    pub shown: bool,
    pub from: [f32; 4],
    pub texture: u32,
    pub tint: Color,
    /// Moved by so many units, then made this many times as large around its middle.
    pub by: Vec2,
    pub size: Vec2,
    /// From the window's left edge on, not the television's.
    pub reach: bool,
}

pub struct Screen {
    model: Model,
    panels: Vec<Panel>,
    /// How far in front the eye is.
    eye: f32,
    /// Where the panels were last, shown or not: left, top, width, height.
    pub places: HashMap<String, [f32; 4]>,
}

/// A flat piece's four corners by its picture's, from points whose places in the picture are known.
fn corners(points: &[(Vec3, Vec2)]) -> Option<([Vec3; 4], [f32; 4])> {
    let low = points.iter().fold(Vec2::MAX, |m, p| m.min(p.1));
    let high = points.iter().fold(Vec2::MIN, |m, p| m.max(p.1));
    // A place in the picture gives one in space, by any three points that are not in a line.
    let (a, b, c, turn) = points.windows(3).find_map(|t| {
        let (u, v) = (t[1].1 - t[0].1, t[2].1 - t[0].1);
        (u.perp_dot(v).abs() > 1e-9).then_some((t[0], t[1], t[2], u.perp_dot(v)))
    })?;
    let place = |at: Vec2| {
        let (u, v, w) = (b.1 - a.1, c.1 - a.1, at - a.1);
        a.0 + (b.0 - a.0) * (w.perp_dot(v) / turn) + (c.0 - a.0) * (u.perp_dot(w) / turn)
    };
    let all = [low, Vec2::new(high.x, low.y), high, Vec2::new(low.x, high.y)];
    Some((all.map(place), [low.x, low.y, high.x - low.x, high.y - low.y]))
}

impl Screen {
    /// `base`: its first texture number.
    pub fn open(file: &str, base: u32, eye: f32) -> Result<Self> {
        let model = Model::bones(file, None)?;
        let mut parents = HashMap::new();
        for n in model.glb.nodes() {
            parents.extend(n.children().map(|c| (c.index(), n.index())));
        }
        let names: Vec<String> = model.glb.nodes().map(|n| n.name().unwrap_or_default().to_owned()).collect();
        let (mut panels, mut textures) = (vec![], HashMap::new());
        for node in model.glb.nodes() {
            for prim in node.mesh().iter().flat_map(|m| m.primitives()) {
                let read = prim.reader(|_| Some(&model.blob));
                let picture = prim.material().pbr_metallic_roughness().base_color_texture().map(|t| t.texture());
                let picture = picture.map(|t| t.source());
                let key = picture.as_ref().map(|p| p.index());
                let next = base + textures.len() as u32;
                if !textures.contains_key(&key) {
                    let png = model.picture(picture)?;
                    ensure!(sdk::texture(next, [png.width(), png.height()], true, &png), "texture refused");
                }
                let texture = *textures.entry(key).or_insert(next);
                let places = read.read_positions().context("no positions")?.map(Vec3::from);
                let uvs = read.read_tex_coords(0).context("no places in the picture")?.into_f32().map(Vec2::from);
                let points: Vec<(Vec3, Vec2)> = places.zip(uvs).collect();
                let joints: Vec<usize> =
                    read.read_joints(0).map_or(vec![], |j| j.into_u16().map(|j| usize::from(j[0])).collect());
                let indices: Vec<usize> =
                    read.read_indices().context("no triangles")?.into_u32().map(|i| i as usize).collect();
                ensure!(indices.iter().all(|i| *i < points.len()), "broken triangles");
                // Two triangles make a panel. Some have more corners, which their picture leaves empty.
                let step = if indices.len().is_multiple_of(6) { 6 } else { indices.len() };
                for piece in indices.chunks(step) {
                    let list: Vec<_> = piece.iter().map(|i| points[*i]).collect();
                    let Some((corners, from)) = corners(&list) else { continue };
                    let (at, bind) = match (node.skin(), joints.get(piece[0])) {
                        (Some(skin), Some(j)) => *model.skins[skin.index()].get(*j).context("broken skin")?,
                        _ => (node.index(), Mat4::IDENTITY),
                    };
                    // A mesh stands under the bone that names it.
                    let named = if node.skin().is_some() { at } else { *parents.get(&at).unwrap_or(&at) };
                    panels.push(Panel { name: names[named].clone(), node: at, bind, corners, from, texture });
                }
            }
        }
        Ok(Self { model, panels, eye, places: HashMap::new() })
    }
    pub fn texture(&self, panel: &str) -> u32 {
        self.panels.iter().find(|p| p.name == panel).map_or(0, |p| p.texture)
    }

    pub fn secs(&mut self, clip: &str) -> Result<f32> {
        let i = self.model.names.iter().position(|n| n == clip).with_context(|| format!("no clip {clip}"))?;
        self.model.secs(i)
    }

    /// With these clips, later ones over earlier, at these seconds.
    pub fn draw(&mut self, c: &mut Canvas, clips: &[(&str, f32)], look: impl Fn(&str, &mut Look)) -> Result<()> {
        let mut motions = vec![];
        for (name, secs) in clips {
            let i = self.model.names.iter().position(|n| n == name).with_context(|| format!("no clip {name}"))?;
            motions.push((i, *secs));
        }
        // The converter's metres, back to the disc's units.
        let world = self.model.world(Mat4::from_scale(Vec3::splat(100.)), &motions)?;
        self.places.clear();
        let mut shown = vec![];
        for p in &self.panels {
            let (by, size) = (Vec2::ZERO, Vec2::ONE);
            let mut l = Look { shown: true, from: p.from, texture: p.texture, tint: [255; 4], by, size, reach: false };
            look(&p.name, &mut l);
            let m = world[p.node] * p.bind;
            let at = p.corners.map(|v| m.transform_point3(v));
            // Panels at one depth are painted in the file's order. Smaller differences are noise.
            let depth = (at.iter().map(|v| v.z).sum::<f32>() * 2.5).round();
            if at.iter().any(|v| v.z > self.eye - 1.) {
                continue;
            }
            let flat = at.map(|v| v.truncate() * (self.eye / (self.eye - v.z)));
            let middle = flat.iter().sum::<Vec2>() / 4.;
            let flat = flat.map(|v| middle + l.by + (v - middle) * l.size);
            let (low, high) = flat.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            let place = [low.x, high.y, high.x - low.x, high.y - low.y];
            self.places.entry(p.name.clone()).or_insert(place);
            if !l.shown || l.tint[3] == 0 {
                continue;
            }
            // What waits beside a television's screen is not to be seen in a wider window.
            if (low.x >= HALF.x - 0.2 || high.x <= 0.2 - HALF.x) && l.by.x == 0. {
                continue;
            }
            // What fills its screen fills any window.
            let edge = HALF - 0.6;
            let left = low.x <= -edge.x;
            let wide = left && high.x >= edge.x;
            let tall = low.y <= -edge.y && high.y >= edge.y;
            let more = Vec2::new(if wide { c.more.x } else { 1. }, if tall { c.more.y } else { 1. });
            let [r, g, b, a] = l.tint;
            let dim = |v: u8| (u16::from(v) * u16::from(a) / 255) as u8;
            let tint = [dim(r), dim(g), dim(b), a];
            let reach = |v: Vec2| if l.reach && left && v.x < middle.x { v * c.more } else { v * more };
            let corners = flat.map(|v| c.at(reach(v)));
            shown.push((depth, Draw::Quad { texture: l.texture, corners, from: l.from, tint }));
        }
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        c.list.extend(shown.into_iter().map(|s| s.1));
        Ok(())
    }
}

#[test]
fn a_panel_has_its_pictures_corners() {
    // The right half of a picture, upside down, its points in any order.
    let at = |x: f32, y: f32| (Vec3::new(x, y, 0.), Vec2::new(0.5 + x / 4., y));
    let (corners, from) = corners(&[at(2., 1.), at(0., 0.), at(0., 1.), at(2., 0.)]).unwrap();
    assert_eq!(from, [0.5, 0., 0.5, 1.]);
    assert_eq!(corners.map(|c| c.truncate().to_array()), [[0., 0.], [2., 0.], [2., 1.], [0., 1.]]);
}
