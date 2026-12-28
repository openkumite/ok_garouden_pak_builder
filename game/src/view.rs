//! The arena and two fighters, and the camera on them.
use crate::{
    Arena, Fighter,
    fight::{Fight, Phase, Player},
    model::Model,
};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec2, Vec3};
use kumite_sdk::scene::{self, Filter, Light, Scene, Shadow, Vertex};

const SPARK: u32 = 9000; // its two textures, past the models' numbers
const BLEND: f32 = 7.;

/// A fighter's nodes as last shown, blended into the next motion.
#[derive(Default)]
struct Last {
    serial: u32,
    from: Vec<Mat4>,
    shown: Vec<Mat4>,
}

#[derive(Default)]
pub struct View {
    arena: Option<Model>,
    pub fighters: [Option<Model>; 2],
    last: [Last; 2],
    /// Middle, side, gap: eased.
    camera: Option<(Vec2, Vec2, f32)>,
}

fn on(p: Vec2, y: f32) -> Vec3 {
    Vec3::new(p.x, y, p.y)
}

impl View {
    pub fn open() -> Result<Self> {
        for (i, name) in ["HIT_S_t01", "GUARD_B_t01"].into_iter().enumerate() {
            let png = crate::png(&crate::read(&format!("vfx/{name}.png"))?)?;
            ensure!(scene::material(SPARK + i as u32, [png.width(), png.height()], Filter::Smooth, &png), "{name}");
        }
        Ok(Self::default())
    }
    pub fn load(&mut self, side: usize, f: &Fighter, costume: usize) -> Result<&mut Model> {
        let name = f.costumes.get(costume).context("no such costume")?;
        let entry = &mut self.fighters[side];
        if entry.as_ref().is_none_or(|m| m.file != format!("{}{name}", f.file)) {
            *entry = None; // first: its meshes leave the engine
            *entry = Some(Model::load(&f.file, 1 + side as u32, Some(name))?);
        }
        (self.last, self.camera) = (Default::default(), None);
        entry.as_mut().context("no fighter")
    }
    pub fn stage(&mut self, arena: &Arena) -> Result<()> {
        if self.arena.as_ref().is_none_or(|m| m.file != arena.file) {
            self.arena = None;
            self.arena = Some(Model::load(&arena.file, 0, None)?);
        }
        Ok(())
    }

    fn fighter(&mut self, i: usize, p: &Player) -> Result<()> {
        let m = self.fighters[i].as_mut().context("no fighter")?;
        let place = Mat4::from_translation(on(p.base, 0.)) * Mat4::from_rotation_y(p.turn);
        let mut world = m.world(place, &[(p.motion.clip, p.tick as f32 / 60.)])?;
        let last = &mut self.last[i];
        if last.serial != p.serial {
            last.serial = p.serial;
            last.from = std::mem::take(&mut last.shown);
        }
        let mix = (p.tick as f32 + 1.) / BLEND;
        if mix < 1. {
            for (w, from) in world.iter_mut().zip(&last.from) {
                *w = *from * (1. - mix) + *w * mix;
            }
        }
        m.show(&world)?;
        last.shown = world;
        Ok(())
    }

    fn scene(&self, eye: Vec3, aim: Vec3, fov: f32, actors: &[Vec2]) -> Scene {
        let mut s = Scene::new(eye.into(), aim.into(), fov);
        s.background = Some([12, 12, 16]);
        s.ambient = [0.66, 0.66, 0.7];
        s.fill = [0.1, 0.1, 0.1];
        let toward = [0.3, 0.85, 0.42];
        s.lights[0] = Light { toward, color: [0.55, 0.51, 0.46] };
        s.lights[1] = Light { toward: [-0.6, 0.4, -0.66], color: [0.24, 0.27, 0.36] };
        if let [a, .., b] | [a @ b] = actors {
            s.shadow = Some(Shadow { toward, floor: 0., alpha: 0.55, around: [on(*a, 0.).into(), on(*b, 0.).into()] });
        }
        s.meshes = self
            .arena
            .iter()
            .chain(self.fighters.iter().take(actors.len()).flatten())
            .flat_map(|m| m.meshes())
            .collect();
        s
    }

    pub fn battle(&mut self, f: &Fight, arena: &Arena, aspect: f32) -> Result<()> {
        for (i, p) in f.players.iter().enumerate() {
            self.fighter(i, p)?;
        }
        let at = [0, 1].map(|i| f.players[i].pos());
        let axis = (at[1] - at[0]).normalize_or(Vec2::X);
        let (now, wide) = ((at[0] + at[1]) / 2., at[0].distance(at[1]));
        // Half the height it must show, for both fighters to fit across.
        let height = |gap: f32| (1.15f32).max((gap / 2. + 0.75) / aspect);
        let model = self.arena.as_ref().context("no arena")?;
        // How far back the camera can go before something of the arena hides the fighters.
        let room = |side: Vec2, far: f32| {
            let eye = on(now + side * far, 1.25);
            let free = [at[0] - axis * 0.3, now, at[1] + axis * 0.3].map(|p| model.free(on(p, 1.1), eye));
            (free.into_iter().fold(1., f32::min) * far - 0.25).min(room(&arena.walls, now, side) - 0.4)
        };
        // From the side, or as near to it as nothing is in the way.
        let need = height(wide) / 0.31;
        let mut best = (f32::MIN, axis.perp());
        for turn in [0f32, 0.3, -0.3, 0.6, -0.6, 0.9, -0.9, 1.2, -1.2] {
            let side = Vec2::from_angle(turn).rotate(axis.perp());
            let score = room(side, need + 0.3).min(need) - turn.abs() * 1.6;
            if score > best.0 {
                best = (score, side);
            }
        }
        let (mid, side, gap) = match self.camera {
            Some((mid, side, gap)) if f.phase != Phase::Ready(0) => {
                (mid.lerp(now, 0.12), side.lerp(best.1, 0.06).normalize_or(best.1), gap + (wide - gap) * 0.08)
            }
            _ => (now, best.1, wide),
        };
        let half = height(gap);
        let far = room(side, half / 0.31 + 0.3).clamp(1.9, half / 0.31);
        self.camera = Some((mid, side, gap));
        let eye = on(mid + side * far, 1.25);
        let mut s = self.scene(eye, on(mid, 1.02), 2. * (half / far).atan(), &at);
        if let Some(hit) = f.impact {
            let glow = Vec3::from(if hit.blocked { [0.35, 0.55, 1.] } else { [1., 0.7, 0.35] });
            let fade = 1. - hit.age as f32 / 16.;
            s.flash = Some(((glow * fade * fade * 1.4).into(), on(hit.at, hit.height).into()));
            let out = (Vec3::from(s.eye) - Vec3::from(s.target)).normalize();
            let right = Vec3::Y.cross(out).normalize();
            let up = out.cross(right);
            let size = if hit.heavy { 0.42 } else { 0.28 } * (0.6 + hit.age as f32 / 12.);
            let v = |x: f32, y: f32| Vertex {
                pos: (on(hit.at, hit.height) + out * 0.35 + (right * x + up * y) * size).into(),
                uv: [0.5 + x * 0.5, 0.5 - y * 0.5],
                color: glow.extend(fade).into(),
                ..Default::default()
            };
            let [a, b, c, d] = [v(-1., -1.), v(1., -1.), v(1., 1.), v(-1., 1.)];
            let points = [a, b, c, a, c, d];
            s.sparks = Some((SPARK + u32::from(hit.blocked), bytemuck::cast_slice(&points).to_vec()));
        }
        scene::show(Some(s));
        Ok(())
    }

    /// The first fighter at a clip's time, seen from around.
    pub fn show(&mut self, clip: (usize, f32), yaw: f32, far: f32) -> Result<()> {
        let m = self.fighters[0].as_mut().context("no fighter")?;
        let world = m.world(Mat4::IDENTITY, &[clip])?;
        let hip = world[m.node("BB_HIP")?].w_axis;
        let at = Vec2::new(hip.x, hip.z);
        m.show(&world)?;
        let eye = on(at + Vec2::from_angle(yaw) * far, 1.5);
        scene::show(Some(self.scene(eye, on(at, 1.), 0.64, &[at])));
        Ok(())
    }
}

/// How far the camera can be from here before a wall is in the way.
fn room(walls: &[Vec<[f32; 2]>], from: Vec2, way: Vec2) -> f32 {
    let mut far = 1e9f32;
    for shape in walls {
        for (k, a) in shape.iter().enumerate() {
            let (a, b) = (Vec2::from(*a), Vec2::from(shape[(k + 1) % shape.len()]));
            let (edge, to) = (b - a, a - from);
            let turn = way.perp_dot(edge);
            let (t, u) = (to.perp_dot(edge) / turn, to.perp_dot(way) / turn);
            if turn.abs() > 1e-6 && t > 0. && (0. ..=1.).contains(&u) {
                far = far.min(t);
            }
        }
    }
    far
}

#[test]
fn the_camera_stays_in_the_room() {
    let walls = [vec![[-3., -3.], [-3., 3.], [3., 3.], [3., -3.]]];
    assert!((room(&walls, Vec2::new(0., 1.), Vec2::Y) - 2.).abs() < 1e-4);
    assert!((room(&walls, Vec2::new(0., 1.), -Vec2::Y) - 4.).abs() < 1e-4);
}
