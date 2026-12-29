//! The converter's GLBs: fighters, posed on the CPU by four weighted joints a vertex, and arenas, drawn at rest.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use gltf::{Gltf, animation::util::ReadOutputs, material::AlphaMode};
use kumite_sdk::scene::{self, Filter, Surface, Vertex};
use std::collections::{HashMap, hash_map::Entry};

#[derive(Clone, Copy)]
struct Local {
    t: Vec3,
    r: Quat,
    s: Vec3,
}

#[derive(Clone)]
enum Keys {
    Move(Vec<Vec3>),
    Turn(Vec<Quat>),
    Scale(Vec<Vec3>),
}

pub struct Clip(Vec<(usize, Vec<f32>, Keys)>);

/// Nodes at rest, and the clips read so far, with their seconds.
#[derive(Default)]
pub struct Bones {
    rest: Vec<Local>,
    order: Vec<(usize, Option<usize>)>,
    pub clips: HashMap<usize, (Clip, f32)>,
}

impl Bones {
    /// Every node's place with these clips at these times, at rest without. They were read before.
    pub fn world(&self, place: Mat4, motions: &[(usize, f32)]) -> Vec<Mat4> {
        let mut local = self.rest.clone();
        for (clip, time) in motions.iter().filter_map(|(clip, time)| Some((&self.clips.get(clip)?.0, *time))) {
            for (node, times, keys) in &clip.0 {
                let j = times.partition_point(|t| *t <= time).min(times.len() - 1);
                let i = j.saturating_sub(1);
                let f = if i == j { 0. } else { ((time - times[i]) / (times[j] - times[i])).clamp(0., 1.) };
                let l = &mut local[*node];
                match keys {
                    Keys::Move(k) => l.t = k[i].lerp(k[j], f),
                    Keys::Scale(k) => l.s = k[i].lerp(k[j], f),
                    Keys::Turn(k) => l.r = k[i].lerp(k[j], f),
                }
            }
        }
        let mut world = vec![Mat4::IDENTITY; local.len()];
        for &(i, parent) in &self.order {
            let n = local[i];
            world[i] = parent.map_or(place, |p| world[p]) * Mat4::from_scale_rotation_translation(n.s, n.r, n.t);
        }
        world
    }

    /// Between two poses: each node's turn from its parent goes on, so that no limb shrinks on the way.
    pub fn blend(&self, from: &[Mat4], to: &[Mat4], mix: f32) -> Vec<Mat4> {
        let mut out = to.to_vec();
        for &(i, parent) in &self.order {
            let local = |w: &[Mat4]| parent.map_or(w[i], |p| w[p].inverse() * w[i]).to_scale_rotation_translation();
            let ((s, r, t), (to_s, to_r, to_t)) = (local(from), local(to));
            let l = Mat4::from_scale_rotation_translation(s.lerp(to_s, mix), r.slerp(to_r, mix), t.lerp(to_t, mix));
            out[i] = parent.map_or(l, |p| out[p] * l);
        }
        out
    }

    /// Turns a node, and all that hangs on it, where it stands.
    pub fn turn(&self, world: &mut [Mat4], node: usize, by: Quat) {
        let at = world[node].w_axis.truncate();
        let by = Mat4::from_translation(at) * Mat4::from_quat(by) * Mat4::from_translation(-at);
        let mut moved = vec![false; world.len()];
        for &(i, parent) in &self.order {
            moved[i] = i == node || parent.is_some_and(|p| moved[p]);
            if moved[i] {
                world[i] = by * world[i];
            }
        }
    }

    /// Turns the neck and the head by a share of the way to this direction, as far as they go from the chest.
    pub fn watch(&self, world: &mut [Mat4], [chest, neck, head]: [usize; 3], aim: Vec3, share: f32) {
        let ahead = |world: &[Mat4], node: usize| world[node].z_axis.truncate().normalize_or(Vec3::Z);
        let body = ahead(world, chest);
        let far = body.angle_between(aim);
        let aim =
            if far > NECK { Quat::IDENTITY.slerp(Quat::from_rotation_arc(body, aim), NECK / far) * body } else { aim };
        let turn = Quat::IDENTITY.slerp(Quat::from_rotation_arc(ahead(world, head), aim), share);
        let to = turn * ahead(world, head);
        self.turn(world, neck, Quat::IDENTITY.slerp(turn, 0.4));
        let rest = Quat::from_rotation_arc(ahead(world, head), to);
        self.turn(world, head, rest);
    }
}

pub struct Part {
    mesh: u32,
    pub skin: usize,
    /// Bind pose, and each vertex's joints and weights.
    pub points: Vec<Vertex>,
    pub joints: Vec<[(usize, f32); 4]>,
    pub posed: Vec<Vertex>,
    /// Its picture among those read with it, and in the engine.
    pub picture: usize,
    texture: u32,
    pub surface: Surface,
    /// Its material has soft edges.
    pub soft: bool,
    /// Its picture has holes: grass, leaves, nets.
    pub holes: bool,
    /// An arena's thing of its own, shown or hidden as one, and a ring's rope, too thin to hide anyone.
    thing: bool,
    rope: bool,
    /// Its triangles, and those of them that are shown.
    faces: Vec<[u32; 3]>,
    pub shown: Vec<[u32; 3]>,
}

/// Its nodes, clips and what it shows. The clips are read as they are first used: a fighter has about 500.
pub struct Model {
    pub file: String,
    pub glb: Gltf,
    pub blob: Vec<u8>,
    pub bones: Bones,
    pub skins: Vec<Vec<(usize, Mat4)>>,
    /// Clip names in the file's order, `own/` before `common/`.
    pub names: Vec<String>,
    materials: Vec<u32>,
    parts: Vec<Part>,
}

impl Drop for Model {
    fn drop(&mut self) {
        for p in &self.parts {
            scene::mesh(p.mesh, 0, Surface::Scenery, false, &[], &[]);
        }
        for &id in &self.materials {
            scene::material(id, [0; 2], Filter::Smooth, &[]);
        }
    }
}

pub const SOLE: f32 = 0.012; // feet stand this deep in the floor
const NECK: f32 = 1.3; // the head turns this far from the chest
const LOW: f32 = 0.6; // a thing this high hides no one
const SLOT: u32 = 1000; // mesh and texture numbers of one model

impl Model {
    /// `costume`: the fighter's mesh node to show, or an arena.
    pub fn load(file: &str, slot: u32, costume: Option<&str>) -> Result<Self> {
        let mut m = Self::bones(file, costume)?;
        m.surfaces(slot * SLOT, costume)?;
        ensure!(!m.parts.is_empty(), "{file} has nothing to show");
        Ok(m)
    }
    /// Its nodes and clips alone.
    pub fn bones(file: &str, costume: Option<&str>) -> Result<Self> {
        Self::parse(&crate::read(file)?, file, costume)
    }
    pub fn parse(bytes: &[u8], file: &str, costume: Option<&str>) -> Result<Self> {
        let glb = Gltf::from_slice(bytes).with_context(|| file.to_owned())?;
        let mut m = Self {
            file: format!("{file}{}", costume.unwrap_or_default()),
            blob: glb.blob.clone().context("no GLB data")?,
            bones: Bones::default(),
            skins: vec![],
            names: glb.animations().map(|a| a.name().unwrap_or_default().to_owned()).collect(),
            materials: vec![],
            parts: vec![],
            glb,
        };
        m.skeleton()?;
        Ok(m)
    }

    fn skeleton(&mut self) -> Result<()> {
        let mut parents = vec![None; self.glb.nodes().len()];
        for node in self.glb.nodes() {
            let (t, r, s) = node.transform().decomposed();
            self.bones.rest.push(Local { t: t.into(), r: Quat::from_array(r), s: s.into() });
            for child in node.children() {
                parents[child.index()] = Some(node.index());
            }
        }
        let mut open: Vec<usize> = (0..parents.len()).filter(|&i| parents[i].is_none()).collect();
        while let Some(i) = open.pop() {
            self.bones.order.push((i, parents[i]));
            open.extend(
                self.glb.nodes().nth(i).into_iter().flat_map(|n| n.children().map(|c| c.index()).collect::<Vec<_>>()),
            );
        }
        for skin in self.glb.skins() {
            let binds = skin.reader(|_| Some(&self.blob)).read_inverse_bind_matrices().context("no bind pose")?;
            self.skins.push(skin.joints().zip(binds).map(|(n, m)| (n.index(), Mat4::from_cols_array_2d(&m))).collect());
        }
        Ok(())
    }

    /// A material's picture in the file, or plain white.
    pub fn picture(&self, picture: Option<gltf::Image>) -> Result<image::RgbaImage> {
        match picture.map(|p| p.source()) {
            Some(gltf::image::Source::View { view, .. }) => {
                crate::png(self.blob.get(view.offset()..view.offset() + view.length()).context("texture range")?)
            }
            _ => Ok(image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))),
        }
    }

    fn surfaces(&mut self, base: u32, costume: Option<&str>) -> Result<()> {
        let (parts, pictures) = self.read(costume)?;
        for (id, png) in (base..).zip(&pictures) {
            ensure!(scene::material(id, [png.width(), png.height()], Filter::Smooth, png), "texture refused");
            self.materials.push(id);
        }
        for (mesh, part) in (base..).zip(parts) {
            let part = Part { mesh, texture: base + part.picture as u32, ..part };
            ensure!(part.send(), "mesh refused");
            self.parts.push(part);
        }
        Ok(())
    }

    /// What it shows, and the pictures of that.
    pub fn read(&mut self, costume: Option<&str>) -> Result<(Vec<Part>, Vec<image::RgbaImage>)> {
        let (mut parts, mut pictures) = (vec![], vec![]);
        // shortcut: people standing around hold the first pose of their idle clip, until arenas move.
        let around = self.names.iter().enumerate().filter(|(_, n)| n.contains("_men_m") || n.contains("_lad_m"));
        let around: Vec<_> = around.filter(|(_, n)| !n.contains("_r")).map(|(i, _)| (i, 0.)).collect();
        let world = self.world(Mat4::IDENTITY, if costume.is_none() { &around } else { &[] })?;
        let mut textures = HashMap::new();
        let broken = if costume.is_none() { self.broken() } else { vec![] };
        for node in self.glb.nodes().filter(|n| !broken.contains(&n.index())) {
            let Some(mesh) = node.mesh().filter(|_| costume.is_none_or(|c| node.name() == Some(c))) else { continue };
            for prim in mesh.primitives() {
                let read = prim.reader(|_| Some(&self.blob));
                let look = prim.material();
                let picture = look.pbr_metallic_roughness().base_color_texture().map(|t| t.texture().source());
                let key = picture.as_ref().map(|p| p.index());
                if let Entry::Vacant(new) = textures.entry(key) {
                    new.insert(pictures.len());
                    pictures.push(self.picture(picture)?);
                }
                let surface = match (costume, look.alpha_mode()) {
                    (Some(_), _) => Surface::Actor,
                    (None, AlphaMode::Blend) => Surface::Translucent,
                    _ => Surface::Scenery,
                };
                let material = match surface {
                    Surface::Actor => [0.1, 18., 0., 1.],
                    Surface::Translucent => [1.; 4],
                    _ => [0.; 4],
                };
                let mut colors = read.read_colors(0).map(|c| c.into_rgba_f32());
                let mut normals = read.read_normals();
                let mut uvs = read.read_tex_coords(0).map(|u| u.into_f32());
                let mut points = vec![];
                for pos in read.read_positions().context("no positions")? {
                    let [r, g, b, a] = colors.as_mut().and_then(Iterator::next).unwrap_or([1.; 4]);
                    let [x, y, z] = normals.as_mut().and_then(Iterator::next).unwrap_or([0., 1., 0.]);
                    points.push(Vertex {
                        pos,
                        uv: uvs.as_mut().and_then(Iterator::next).unwrap_or_default(),
                        color: [r.powf(1. / 2.2), g.powf(1. / 2.2), b.powf(1. / 2.2), a],
                        material,
                        normal: [x, y, z, 0.],
                    });
                }
                let mut joints = vec![];
                if let (Some(skin), Some(j), Some(w)) = (node.skin(), read.read_joints(0), read.read_weights(0)) {
                    let count = self.skins[skin.index()].len();
                    for (j, w) in j.into_u16().zip(w.into_f32()) {
                        joints.push([0, 1, 2, 3].map(|k| (usize::from(j[k]), w[k])));
                    }
                    ensure!(
                        joints.len() == points.len() && joints.iter().flatten().all(|j| j.0 < count),
                        "broken skin"
                    );
                }
                let indices: Vec<u32> = read.read_indices().context("no triangles")?.into_u32().collect();
                let mut faces = indices.as_chunks::<3>().0.to_vec();
                ensure!(faces.as_flattened().iter().all(|i| (*i as usize) < points.len()), "broken triangles");
                if node.name().is_some_and(|n| n.ends_with("SB_dummy")) {
                    // A black box around one gym: it hides the town outside its windows.
                    faces.retain(|f| f.iter().any(|i| points[*i as usize].color[..3] != [0.; 3]));
                }
                let mut part = Part {
                    mesh: 0,
                    skin: node.skin().map_or(0, |s| s.index()),
                    posed: points.clone(),
                    points,
                    joints,
                    picture: textures[&key],
                    texture: 0,
                    surface,
                    soft: look.alpha_mode() == AlphaMode::Blend,
                    holes: look.alpha_mode() == AlphaMode::Mask,
                    thing: node.name().is_some_and(|n| !n.starts_with("arena") && !n.contains("FOUT")),
                    rope: node.name().is_some_and(|n| n.starts_with("sb_rp")),
                    shown: faces.clone(),
                    faces,
                };
                if part.joints.is_empty() {
                    for v in &mut part.posed {
                        v.pos = world[node.index()].transform_point3(v.pos.into()).into();
                    }
                } else {
                    part.pose(&self.skins, &world);
                }
                parts.push(part);
            }
        }
        Ok((parts, pictures))
    }

    /// The nodes of an arena's objects in pieces: beside each stands the whole one, its name with "obj" or no number.
    fn broken(&self) -> Vec<usize> {
        let named: Vec<(usize, &str, &str)> = (self.glb.nodes().filter(|n| n.mesh().is_some()))
            .filter_map(|n| n.name()?.split_once(".xsi").map(|(file, part)| (n.index(), file, part)))
            .collect();
        let piece = |&(_, file, part): &(usize, &str, &str)| {
            let whole = part.trim_end_matches(|c: char| c.is_ascii_digit());
            let beside = |o: &(usize, &str, &str)| o.1 == file && (o.2.contains("obj") || o.2 == whole);
            // Falling petals have a whole one too, and are not broken.
            whole != part && !part.contains("obj") && !file.contains("hanabira") && named.iter().any(beside)
        };
        named.iter().filter(|n| piece(n)).map(|n| n.0).collect()
    }

    pub fn meshes(&self) -> impl Iterator<Item = u32> + '_ {
        self.parts.iter().filter(|p| !p.shown.is_empty()).map(|p| p.mesh)
    }

    /// Leaves out what stands between the camera and the fighters: [`Part::cut`].
    pub fn open(&mut self, eye: Vec3, side: Vec3, front: f32, places: &[Vec3]) -> Result<()> {
        for p in &mut self.parts {
            ensure!(!p.cut(eye, side, front, places) || p.send(), "mesh refused");
        }
        Ok(())
    }

    /// The node of this name.
    pub fn node(&self, name: &str) -> Result<usize> {
        self.glb.nodes().position(|n| n.name() == Some(name)).with_context(|| format!("no {name} in {}", self.file))
    }

    fn clip(&mut self, i: usize) -> Result<&(Clip, f32)> {
        if !self.bones.clips.contains_key(&i) {
            let clip = self.glb.animations().nth(i).context("no such clip")?;
            let (mut tracks, mut secs) = (vec![], 0f32);
            for c in clip.channels() {
                let read = c.reader(|_| Some(&self.blob));
                let times: Vec<f32> = read.read_inputs().context("no times")?.collect();
                let keys = match read.read_outputs().context("no keys")? {
                    ReadOutputs::Translations(v) => Keys::Move(v.map(Vec3::from).collect()),
                    ReadOutputs::Rotations(v) => Keys::Turn(v.into_f32().map(Quat::from_array).collect()),
                    ReadOutputs::Scales(v) => Keys::Scale(v.map(Vec3::from).collect()),
                    ReadOutputs::MorphTargetWeights(_) => continue,
                };
                let count = match &keys {
                    Keys::Move(k) | Keys::Scale(k) => k.len(),
                    Keys::Turn(k) => k.len(),
                };
                ensure!(count == times.len() && count > 0, "broken clip");
                secs = secs.max(times[count - 1]);
                tracks.push((c.target().node().index(), times, keys));
            }
            self.bones.clips.insert(i, (Clip(tracks), secs));
        }
        self.bones.clips.get(&i).context("no such clip")
    }

    /// Takes another fighter's clip, its nodes found by name, and gives its number here.
    pub fn adopt(&mut self, from: &mut Model, clip: usize) -> Result<usize> {
        let here: HashMap<&str, usize> = self.glb.nodes().filter_map(|n| Some((n.name()?, n.index()))).collect();
        let there: Vec<Option<usize>> = from.glb.nodes().map(|n| here.get(n.name()?).copied()).collect();
        let (Clip(tracks), secs) = from.clip(clip)?;
        let tracks = tracks.iter().filter_map(|(n, t, k)| Some((there[*n]?, t.clone(), k.clone()))).collect();
        let secs = *secs;
        let id = self.names.len() + self.bones.clips.len();
        self.bones.clips.insert(id, (Clip(tracks), secs));
        Ok(id)
    }

    /// Leaves the clips of others, taken for the last match.
    pub fn forget(&mut self) {
        self.bones.clips.retain(|i, _| *i < self.names.len());
    }

    pub fn secs(&mut self, clip: usize) -> Result<f32> {
        Ok(self.clip(clip)?.1)
    }

    /// Every node's place with these clips at these times, at rest without.
    pub fn world(&mut self, place: Mat4, motions: &[(usize, f32)]) -> Result<Vec<Mat4>> {
        for (clip, _) in motions {
            self.clip(*clip)?;
        }
        Ok(self.bones.world(place, motions))
    }

    /// Its skin's points in this pose.
    pub fn points(&mut self, world: &[Mat4]) -> impl Iterator<Item = Vec3> + '_ {
        self.parts.iter_mut().for_each(|p| p.pose(&self.skins, world));
        self.parts.iter().flat_map(|p| &p.posed).map(|v| v.pos.into())
    }

    pub fn show(&mut self, world: &[Mat4]) -> Result<()> {
        self.parts.iter_mut().for_each(|p| p.pose(&self.skins, world));
        // Some motions go through the floor, as deep as a hand is wide: stand them on it.
        let low = self.parts.iter().flat_map(|p| &p.posed).fold(0f32, |low, v| low.min(v.pos[1]));
        let lift = (-SOLE - low).max(0.);
        for p in &mut self.parts {
            p.posed.iter_mut().for_each(|v| v.pos[1] += lift);
            ensure!(scene::mesh_move(p.mesh, &p.posed), "cannot pose {}", self.file);
        }
        Ok(())
    }
}

/// The triangle is somewhere between here and there.
fn crosses([a, b, c]: [Vec3; 3], from: Vec3, to: Vec3) -> bool {
    let (way, u, v, s) = (to - from, b - a, c - a, from - a);
    let (p, q) = (way.cross(v), s.cross(u));
    let turn = 1. / u.dot(p);
    let (x, y, t) = (s.dot(p) * turn, way.dot(q) * turn, v.dot(q) * turn);
    x >= 0. && y >= 0. && x + y <= 1. && (0. ..=1.).contains(&t)
}

#[test]
fn a_wall_between_the_eye_and_a_fighter_is_seen() {
    let wall = [Vec3::new(-1., 0., 1.), Vec3::new(1., 0., 1.), Vec3::new(0., 3., 1.)];
    assert!(crosses(wall, Vec3::new(0., 1., 3.), Vec3::Y));
    assert!(
        !crosses(wall, Vec3::new(0., 1., 0.5), Vec3::Y) && !crosses(wall, Vec3::new(3., 1., 3.), Vec3::new(3., 1., 0.))
    );
}

impl Part {
    /// Leaves out all beyond `front`, on the way `side`, and what is on the lines from the eye to these places. Low
    /// things stay. True when it shows other triangles than before.
    pub fn cut(&mut self, eye: Vec3, side: Vec3, front: f32, places: &[Vec3]) -> bool {
        let at = |i: u32| Vec3::from(self.posed[i as usize].pos);
        let crossed = |f: &[u32; 3]| places.iter().any(|to| crosses(f.map(at), eye, *to));
        let shown: Vec<[u32; 3]> = if self.thing {
            let (sum, top) =
                self.posed.iter().fold((Vec3::ZERO, 0f32), |(s, t), v| (s + Vec3::from(v.pos), t.max(v.pos[1])));
            let near = sum.dot(side) > front * self.posed.len() as f32;
            let hides = top > LOW && (near || !self.rope && self.faces.iter().any(crossed));
            if hides { vec![] } else { self.faces.clone() }
        } else {
            let hides = |f: &[u32; 3]| {
                let t = f.map(at);
                t.iter().any(|v| v.y > LOW) && (t.iter().all(|v| v.dot(side) > front) || crossed(f))
            };
            self.faces.iter().filter(|f| !hides(f)).copied().collect()
        };
        let new = shown != self.shown;
        self.shown = shown;
        new
    }
    fn send(&self) -> bool {
        let moves = self.surface == Surface::Actor;
        scene::mesh(self.mesh, self.texture, self.surface, moves, &self.posed, self.shown.as_flattened())
    }
    fn pose(&mut self, skins: &[Vec<(usize, Mat4)>], world: &[Mat4]) {
        let Some(skin) = skins.get(self.skin) else { return };
        let bones: Vec<Mat4> = skin.iter().map(|(node, bind)| world[*node] * *bind).collect();
        for ((v, joints), out) in self.points.iter().zip(&self.joints).zip(&mut self.posed) {
            let m = joints.iter().filter(|j| j.1 > 0.).fold(Mat4::ZERO, |m, &(j, w)| m + bones[j] * w);
            let [x, y, z, _] = v.normal;
            out.pos = m.transform_point3(v.pos.into()).into();
            out.normal = m.transform_vector3(Vec3::new(x, y, z)).normalize_or_zero().extend(0.).into();
        }
    }
}
