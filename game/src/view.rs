//! The arena and its fighters, and the camera on them.
use crate::{
    Arena, Fighter,
    fight::{Act, Fight, Mode, Phase, Player},
    model::Model,
};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec2, Vec3};
use kumite_sdk::scene::{self, Filter, Light, Scene, Shadow, Vertex};

const SPARK: u32 = 9000; // its two textures, past the models' numbers
const TAN: f32 = 0.31; // of half the camera's angle

const NECK: f32 = 1.3; // the head turns this far from the chest
const BEHIND: f32 = 2.2; // and does not follow who is farther round

/// A fighter's nodes as last shown, blended into the next motion.
#[derive(Default)]
struct Last {
    serial: u32,
    from: Vec<Mat4>,
    /// Before the head turns to the opponent.
    shown: Vec<Mat4>,
    /// Where the head looks, and how much of the way it has turned there.
    aim: Vec3,
    watch: f32,
}

#[derive(Default)]
pub struct View {
    arena: Option<Model>,
    pub fighters: [Option<Model>; 4],
    last: [Last; 4],
    /// Middle, side, gap: eased.
    camera: Option<(Vec2, Vec2, f32)>,
    /// Over each fighter's head on the screen, from its middle, in halves of its height.
    pub heads: Vec<[f32; 2]>,
    /// How far each face is from the opponent it watches, and from where its motion has it.
    #[cfg(test)]
    pub off: Vec<Option<[f32; 2]>>,
    #[cfg(test)]
    pub bodies: Vec<crate::body::Pose>,
}

/// Turns the neck and the head by a share of the way to this direction, as far as they go from the chest.
fn watch(m: &Model, world: &mut [Mat4], aim: Vec3, share: f32) -> Result<()> {
    let [chest, neck, head] = [m.node("BB_MUNE")?, m.node("BB_KUBI")?, m.node("BB_ATAMA")?];
    let ahead = |world: &[Mat4], node: usize| world[node].z_axis.truncate().normalize_or(Vec3::Z);
    let body = ahead(world, chest);
    let far = body.angle_between(aim);
    let aim =
        if far > NECK { Quat::IDENTITY.slerp(Quat::from_rotation_arc(body, aim), NECK / far) * body } else { aim };
    let turn = Quat::IDENTITY.slerp(Quat::from_rotation_arc(ahead(world, head), aim), share);
    let to = turn * ahead(world, head);
    m.turn(world, neck, Quat::IDENTITY.slerp(turn, 0.4));
    let rest = Quat::from_rotation_arc(ahead(world, head), to);
    m.turn(world, head, rest);
    Ok(())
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

    fn fighter(&mut self, i: usize, p: &Player, foe: Vec3) -> Result<()> {
        let m = self.fighters[i].as_mut().context("no fighter")?;
        let place = Mat4::from_translation(on(p.base, 0.)) * Mat4::from_rotation_y(p.turn);
        let mut world = m.world(place, &[(p.motion.clip, p.tick as f32 / 60.)])?;
        let last = &mut self.last[i];
        if last.serial != p.serial {
            last.serial = p.serial;
            last.from = std::mem::take(&mut last.shown);
        }
        let mix = p.mix();
        if mix >= 1. {
            last.from.clear(); // or a motion that starts over would come from there again
        } else if last.from.len() == world.len() {
            let pushed = Mat4::from_translation(on(p.pushed, 0.));
            let from: Vec<Mat4> = last.from.iter().map(|w| pushed * *w).collect();
            world = m.blend(&from, &world, mix);
        }
        let first = last.shown.is_empty() && last.from.is_empty();
        last.shown.clone_from(&world);
        let from = world[m.node("BB_ATAMA")?].w_axis.truncate();
        let chest = world[m.node("BB_MUNE")?].z_axis.truncate();
        // The chin stays a little down.
        let aim = ((foe - from).normalize_or(chest) - Vec3::Y * 0.1).normalize_or(Vec3::Z);
        let ready = matches!(
            p.act,
            Act::Stand | Act::Walk(_) | Act::Guard(_) | Act::Block | Act::Strike | Act::Reach | Act::Rise(_)
        );
        let sees = p.hp > 0 && ready && chest.angle_between(aim) < BEHIND;
        let ease = if first { 1. } else { 0.25 };
        last.aim = last.aim.lerp(aim, ease).normalize_or(aim);
        last.watch += (f32::from(u8::from(sees)) - last.watch) * ease;
        #[cfg(test)]
        let own = world[m.node("BB_ATAMA")?].z_axis.truncate().angle_between(aim);
        watch(m, &mut world, last.aim, last.watch)?;
        #[cfg(test)]
        {
            let now = world[m.node("BB_ATAMA")?].z_axis.truncate().angle_between(aim);
            self.bodies.push(crate::body::Joints::new(m)?.pose(&world));
            self.off.push(sees.then_some([now, own]));
        }
        m.show(&world)?;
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
        let corner = |f: fn(Vec2, Vec2) -> Vec2| actors.iter().copied().reduce(f).unwrap_or_default();
        let around = [corner(Vec2::min), corner(Vec2::max)].map(|p| on(p, 0.).into());
        s.shadow = Some(Shadow { toward, floor: 0., alpha: 0.55, around });
        s.meshes = self
            .arena
            .iter()
            .chain(self.fighters.iter().take(actors.len()).flatten())
            .flat_map(|m| m.meshes())
            .collect();
        s
    }

    pub fn battle(&mut self, f: &Fight, aspect: f32) -> Result<()> {
        #[cfg(test)]
        self.off.clear();
        #[cfg(test)]
        self.bodies.clear();
        for (i, p) in f.players.iter().enumerate() {
            let foe = f.foe(i);
            let head = self.fighters[foe].as_ref().map(|m| m.node("BB_ATAMA")).transpose()?;
            // Where it was a moment ago is near enough.
            let at = head.and_then(|h| Some(self.last[foe].shown.get(h)?.w_axis.truncate()));
            self.fighter(i, p, at.unwrap_or(on(f.players[foe].pos(), 1.6)))?;
        }
        let at: Vec<Vec2> = f.players.iter().map(Player::pos).collect();
        // The fallen of a group are left out, or they would hold the camera.
        let up = |p: &&Player| p.hp > 0 || f.rules.mode == Mode::Duel || f.phase != Phase::Fight;
        let seen: Vec<Vec2> = f.players.iter().filter(up).map(Player::pos).collect();
        let span = |way: Vec2| {
            let along = seen.iter().map(|p| p.dot(way));
            (along.clone().fold(f32::MAX, f32::min), along.fold(f32::MIN, f32::max))
        };
        let (left, right) = span(f.right);
        let (near, far) = span(f.right.perp());
        let now = f.right * ((left + right) / 2.) + f.right.perp() * ((near + far) / 2.);
        // Who stands nearer looks wider apart.
        let wide = right - left + (far - near) * 0.5;
        // Half the height it must show, for all fighters to fit across.
        // A group's upper display needs room over the heads.
        let (least, beside) = if f.players.len() > 2 { (1.6f32, 1.3) } else { (1.15, 0.75) };
        let height = |gap: f32| least.max((gap / 2. + beside) / aspect);
        let toward = f.right.perp();
        let (mid, side, gap) = match self.camera {
            Some((mid, side, gap)) if f.phase != Phase::Ready(0) => {
                // By its angle: a throw can turn the pair around.
                let turn = Vec2::from_angle(side.angle_to(toward) * 0.08);
                (mid.lerp(now, 0.12), turn.rotate(side), gap + (wide - gap) * 0.08)
            }
            _ => (now, toward, wide),
        };
        self.camera = Some((mid, side, gap));
        let far = height(gap) / TAN;
        let eye = on(mid + side * far, 1.25);
        let aside = f.right * 0.3;
        let mut places = vec![now];
        places.extend(seen.iter().flat_map(|p| [*p - aside, *p, *p + aside]));
        let places: Vec<Vec3> = places.iter().flat_map(|p| [0.5, 1.1, 1.7].map(|y| on(*p, y))).collect();
        let front = seen.iter().map(|p| p.dot(side)).fold(f32::MIN, f32::max) + 0.3;
        self.arena.as_mut().context("no arena")?.open(eye, on(side, 0.), front, &places)?;
        let mut s = self.scene(eye, on(mid, 1.02), 2. * TAN.atan(), &at);
        let out = (Vec3::from(s.eye) - Vec3::from(s.target)).normalize();
        let right = Vec3::Y.cross(out).normalize();
        let up = out.cross(right);
        let over = |p: &Player| {
            let high = if matches!(p.act, Act::Fall | Act::Down(_)) { 0.9 } else { 1.85 };
            let way = on(p.pos(), high) - eye;
            let deep = -way.dot(out).min(-0.1) * TAN;
            [way.dot(right) / deep, way.dot(up) / deep]
        };
        self.heads = f.players.iter().map(over).collect();
        if let Some(hit) = f.impact {
            let glow = Vec3::from(if hit.blocked { [0.35, 0.55, 1.] } else { [1., 0.7, 0.35] });
            let fade = 1. - hit.age as f32 / 16.;
            s.flash = Some(((glow * fade * fade * 1.4).into(), on(hit.at, hit.height).into()));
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
