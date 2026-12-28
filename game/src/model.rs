//! The converter's GLBs: fighters, posed on the CPU by four weighted joints a vertex, and arenas, drawn at rest.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use gltf::{Gltf, animation::util::ReadOutputs, material::AlphaMode};
use kumite_sdk::scene::{self, Filter, Surface, Vertex};
use std::collections::HashMap;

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

struct Clip(Vec<(usize, Vec<f32>, Keys)>);

struct Part {
    mesh: u32,
    skin: usize,
    /// Bind pose, and each vertex's joints and weights.
    points: Vec<Vertex>,
    joints: Vec<[(usize, f32); 4]>,
    posed: Vec<Vertex>,
}

/// Its nodes, clips and what it shows. The clips are read as they are first used: a fighter has about 500.
pub struct Model {
    pub file: String,
    glb: Gltf,
    blob: Vec<u8>,
    rest: Vec<Local>,
    order: Vec<(usize, Option<usize>)>,
    skins: Vec<Vec<(usize, Mat4)>>,
    /// Clip names in the file's order, `own/` before `common/`.
    pub names: Vec<String>,
    clips: HashMap<usize, (Clip, f32)>,
    materials: Vec<u32>,
    parts: Vec<Part>,
    /// An arena's triangles, for what hides the fighters.
    solid: Vec<[Vec3; 3]>,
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

const SLOT: u32 = 1000; // mesh and texture numbers of one model

impl Model {
    /// `costume`: the fighter's mesh node to show, or an arena.
    pub fn load(file: &str, slot: u32, costume: Option<&str>) -> Result<Self> {
        let glb = Gltf::from_slice(&crate::read(file)?).with_context(|| file.to_owned())?;
        let mut m = Self {
            file: format!("{file}{}", costume.unwrap_or_default()),
            blob: glb.blob.clone().context("no GLB data")?,
            rest: vec![],
            order: vec![],
            skins: vec![],
            names: glb.animations().map(|a| a.name().unwrap_or_default().to_owned()).collect(),
            clips: HashMap::new(),
            materials: vec![],
            parts: vec![],
            solid: vec![],
            glb,
        };
        m.skeleton()?;
        m.surfaces(slot * SLOT, costume)?;
        ensure!(!m.parts.is_empty(), "{file} has nothing to show");
        Ok(m)
    }

    fn skeleton(&mut self) -> Result<()> {
        let mut parents = vec![None; self.glb.nodes().len()];
        for node in self.glb.nodes() {
            let (t, r, s) = node.transform().decomposed();
            self.rest.push(Local { t: t.into(), r: Quat::from_array(r), s: s.into() });
            for child in node.children() {
                parents[child.index()] = Some(node.index());
            }
        }
        let mut open: Vec<usize> = (0..parents.len()).filter(|&i| parents[i].is_none()).collect();
        while let Some(i) = open.pop() {
            self.order.push((i, parents[i]));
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

    fn surfaces(&mut self, base: u32, costume: Option<&str>) -> Result<()> {
        // shortcut: people standing around hold the first pose of their idle clip, until arenas move.
        let around = self.names.iter().enumerate().filter(|(_, n)| n.contains("_men_m") || n.contains("_lad_m"));
        let around: Vec<_> = around.filter(|(_, n)| !n.contains("_r")).map(|(i, _)| (i, 0.)).collect();
        let world = self.world(Mat4::IDENTITY, if costume.is_none() { &around } else { &[] })?;
        let mut textures = HashMap::new();
        for node in self.glb.nodes() {
            let Some(mesh) = node.mesh().filter(|_| costume.is_none_or(|c| node.name() == Some(c))) else { continue };
            for prim in mesh.primitives() {
                let read = prim.reader(|_| Some(&self.blob));
                let look = prim.material();
                let picture = look.pbr_metallic_roughness().base_color_texture().map(|t| t.texture().source());
                let key = picture.as_ref().map(|p| p.index());
                if !textures.contains_key(&key) {
                    let id = base + textures.len() as u32;
                    let png = match picture.map(|p| p.source()) {
                        Some(gltf::image::Source::View { view, .. }) => crate::png(
                            self.blob.get(view.offset()..view.offset() + view.length()).context("texture range")?,
                        )?,
                        _ => image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])),
                    };
                    ensure!(scene::material(id, [png.width(), png.height()], Filter::Smooth, &png), "texture refused");
                    self.materials.push(id);
                    textures.insert(key, id);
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
                let mut part = Part {
                    mesh: base + self.parts.len() as u32,
                    skin: node.skin().map_or(0, |s| s.index()),
                    posed: points.clone(),
                    points,
                    joints,
                };
                if part.joints.is_empty() {
                    for v in &mut part.posed {
                        v.pos = world[node.index()].transform_point3(v.pos.into()).into();
                    }
                } else {
                    part.pose(&self.skins, &world);
                }
                let moves = costume.is_some();
                ensure!(scene::mesh(part.mesh, textures[&key], surface, moves, &part.posed, &indices), "mesh refused");
                if costume.is_none() {
                    let at = |i: u32| part.posed.get(i as usize).map_or(Vec3::ZERO, |v| v.pos.into());
                    self.solid.extend(indices.as_chunks::<3>().0.iter().map(|t| t.map(at)));
                }
                self.parts.push(part);
            }
        }
        Ok(())
    }

    pub fn meshes(&self) -> impl Iterator<Item = u32> + '_ {
        self.parts.iter().map(|p| p.mesh)
    }

    /// How much of the way from here to there is free, 0 to 1.
    pub fn free(&self, from: Vec3, to: Vec3) -> f32 {
        let way = to - from;
        let hits = self.solid.iter().filter_map(|[a, b, c]| {
            let (u, v, s) = (b - a, c - a, from - a);
            let (p, q) = (way.cross(v), s.cross(u));
            let turn = 1. / u.dot(p);
            let (x, y, t) = (s.dot(p) * turn, way.dot(q) * turn, v.dot(q) * turn);
            (x >= 0. && y >= 0. && x + y <= 1. && t > 0.).then_some(t)
        });
        hits.fold(1., f32::min)
    }

    /// The node of this name.
    pub fn node(&self, name: &str) -> Result<usize> {
        self.glb.nodes().position(|n| n.name() == Some(name)).with_context(|| format!("no {name} in {}", self.file))
    }

    fn clip(&mut self, i: usize) -> Result<&(Clip, f32)> {
        if !self.clips.contains_key(&i) {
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
            self.clips.insert(i, (Clip(tracks), secs));
        }
        self.clips.get(&i).context("no such clip")
    }

    /// Takes another fighter's clip, its nodes found by name, and gives its number here.
    pub fn adopt(&mut self, from: &mut Model, clip: usize) -> Result<usize> {
        let here: HashMap<&str, usize> = self.glb.nodes().filter_map(|n| Some((n.name()?, n.index()))).collect();
        let there: Vec<Option<usize>> = from.glb.nodes().map(|n| here.get(n.name()?).copied()).collect();
        let (Clip(tracks), secs) = from.clip(clip)?;
        let tracks = tracks.iter().filter_map(|(n, t, k)| Some((there[*n]?, t.clone(), k.clone()))).collect();
        let secs = *secs;
        let id = self.names.len() + self.clips.len();
        self.clips.insert(id, (Clip(tracks), secs));
        Ok(id)
    }

    pub fn secs(&mut self, clip: usize) -> Result<f32> {
        Ok(self.clip(clip)?.1)
    }

    /// Every node's place with these clips at these times, at rest without.
    pub fn world(&mut self, place: Mat4, motions: &[(usize, f32)]) -> Result<Vec<Mat4>> {
        let mut local = self.rest.clone();
        for &(clip, time) in motions {
            for (node, times, keys) in &self.clip(clip)?.0.0 {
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
        Ok(world)
    }

    pub fn show(&mut self, world: &[Mat4]) -> Result<()> {
        for p in &mut self.parts {
            p.pose(&self.skins, world);
            ensure!(scene::mesh_move(p.mesh, &p.posed), "cannot pose {}", self.file);
        }
        Ok(())
    }
}

impl Part {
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
