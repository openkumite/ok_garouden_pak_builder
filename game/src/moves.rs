//! What a fighter can do, found among the clips of their GLB. The disc's own move tables are not decoded: a strike's
//! button, height, reach and moment of contact are measured on its motion.
use crate::{
    body::{Joints, Pose, Size},
    model::Model,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3};

pub const TICKS: f32 = 60.;

/// What a strike lands with: where it is farthest ahead of the hip.
#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub tick: u32,
    pub reach: f32,
    pub height: f32,
    /// 0 left hand, 1 right hand, 2 left foot, 3 right foot.
    pub limb: usize,
    /// It comes in from the side, not straight.
    pub hook: bool,
}

/// How a fighter lies at a motion's end: on the back, and their turn from the motion's own front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lying {
    pub back: bool,
    pub turn: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Motion {
    pub clip: usize,
    pub ticks: u32,
    /// Where the hip is over the floor, 30 a second: motions carry their own steps, in metres, ahead is +y.
    pub root: Vec<Vec2>,
    /// The joints at the same moments, in the motion's own space.
    pub body: Vec<Pose>,
    pub strike: Option<Strike>,
    pub lying: Option<Lying>,
}

impl Motion {
    pub fn body(&self, tick: u32) -> Option<&Pose> {
        self.body.get((tick.min(self.ticks) / 2) as usize).or(self.body.last())
    }
    pub fn root(&self, tick: u32) -> Vec2 {
        let at = tick.min(self.ticks) as f32 / 2.;
        let i = (at as usize).min(self.root.len().saturating_sub(1));
        let j = (i + 1).min(self.root.len().saturating_sub(1));
        self.root.get(i).zip(self.root.get(j)).map_or(Vec2::ZERO, |(a, b)| a.lerp(*b, at.fract()))
    }
}

/// Heights a strike comes at, and is guarded at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    High,
    Mid,
    Low,
}
pub const LEVELS: [Level; 3] = [Level::High, Level::Mid, Level::Low];

impl Strike {
    pub fn level(&self) -> Level {
        match self.height {
            h if h >= 1.25 => Level::High,
            h if h >= 0.85 => Level::Mid,
            _ => Level::Low,
        }
    }
    pub fn damage(&self) -> i32 {
        3 + self.tick as i32 / 4 + if self.limb > 1 { 2 } else { 0 }
    }
}

/// Every motion a fighter uses. Those by side: straight, from their left, from their right.
#[derive(Clone, Debug, Default)]
pub struct Kit {
    pub size: Size,
    pub stand: Motion,
    /// Ahead, back, left, right.
    pub walk: [Motion; 4],
    /// By button, then by the held direction: none, ahead, down.
    pub strikes: [[Motion; 3]; 4],
    pub reach: Motion,
    /// Throws and holds: the attacker's motion and the victim's, in one space.
    pub throws: Vec<[Motion; 2]>,
    /// The victims' halves as clips of each other fighter's own model.
    pub victims: Vec<Vec<usize>>,
    /// High and low.
    pub guard: [Motion; 2],
    /// By level, then side.
    pub block: [[Motion; 3]; 3],
    pub hurt: [[Motion; 3]; 3],
    pub stagger: [[Motion; 3]; 3],
    pub fall: [[Motion; 3]; 3],
    /// Face up and face down.
    pub down: [Motion; 2],
    pub rise: [Motion; 2],
    pub intro: Motion,
    pub win: Motion,
}

struct Find<'a> {
    m: &'a mut Model,
    hip: usize,
    head: usize,
    feet: [usize; 2],
    hands: [usize; 2],
    chest: usize,
    joints: Joints,
}

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

impl Find<'_> {
    fn motion(&mut self, clip: usize) -> Result<Motion> {
        let secs = self.m.secs(clip)?;
        let mut out = Motion { clip, ticks: (secs * TICKS).round() as u32, ..Default::default() };
        let mut best: Option<(f32, Strike)> = None;
        let mut before = None;
        for k in 0..=out.ticks.div_ceil(2) {
            let w = self.m.world(Mat4::IDENTITY, &[(clip, (k as f32 / 30.).min(secs))])?;
            let at = |n: usize| w[n].w_axis.truncate();
            let hip = at(self.hip);
            out.root.push(flat(hip));
            out.body.push(self.joints.pose(&w));
            let limbs = [self.hands[0], self.hands[1], self.feet[0], self.feet[1]].map(at);
            for (limb, p) in limbs.into_iter().enumerate() {
                // A foot on its way or on the floor is a step, not a kick.
                let (reach, kick) = (p.z - hip.z, limb > 1);
                if kick && (p.y < 0.35 || reach < 0.75) || k < 3 {
                    continue;
                }
                let score = reach + if kick { 1. } else { 0. };
                if best.is_none_or(|b| score > b.0) {
                    let last: [Vec3; 4] = before.unwrap_or(limbs);
                    let by = p - last[limb];
                    let hook = by.x.abs() > by.z.abs();
                    best = Some((score, Strike { tick: k * 2, reach, height: p.y, limb, hook }));
                }
            }
            before = Some(limbs);
            if k == out.ticks.div_ceil(2) && hip.y < 0.5 {
                let back = w[self.chest].z_axis.y > 0.;
                let front =
                    flat(at(self.feet[0]) + at(self.feet[1]) - at(self.head) * 2.) * if back { 1. } else { -1. };
                out.lying = Some(Lying { back, turn: front.x.atan2(front.y) });
            }
        }
        out.strike = best.map(|b| b.1);
        Ok(out)
    }
    fn index(&self, name: &str) -> Option<usize> {
        self.m.names.iter().position(|n| n == name)
    }
    fn named(&mut self, name: &str) -> Result<Motion> {
        let i = self.index(&format!("common/{name}")).with_context(|| format!("no {name} in {}", self.m.file))?;
        self.motion(i)
    }
    fn sides(&mut self, names: [String; 3]) -> Result<[Motion; 3]> {
        let [a, b, c] = names;
        Ok([self.named(&a)?, self.named(&b)?, self.named(&c)?])
    }
}

/// Clips among the strikes that are none, or belong to one they follow.
const OTHER: [&str; 29] = [
    "WALK", "UKE", "WEAV", "GUARD", "YARA", "SABAKI", "ATE", "TUKAMI", "HIZA", "KNEE", "COMB", "_HIT", "_GS", "_GD",
    "STOPING", "SWAY", "KUBI", "BACKSTEP", "DUCK", "CROSS", "ROUND", "POSE", "HEADBAD", "START", "WIN", "SETUP",
    "_TAME", "THROW", "KAGAMI",
];

impl Kit {
    pub fn motions(&self) -> impl Iterator<Item = &Motion> {
        let sided = [&self.block, &self.hurt, &self.stagger, &self.fall];
        let some = [&self.stand, &self.reach, &self.intro, &self.win];
        some.into_iter()
            .chain(self.walk.iter().chain(&self.guard).chain(&self.down).chain(&self.rise))
            .chain(self.strikes.as_flattened().iter().chain(self.throws.as_flattened()))
            .chain(sided.into_iter().flat_map(|s| s.as_flattened()))
    }
    /// The strongest strike, the secret technique's.
    // shortcut: the original has one for each fighter, until its move tables are decoded.
    pub fn secret(&self) -> &Motion {
        let damage = |m: &&Motion| m.strike.map_or(0, |s| s.damage());
        self.strikes.iter().flatten().max_by_key(damage).unwrap_or(&self.stand)
    }
    pub fn new(m: &mut Model) -> Result<Self> {
        let mut f = Find {
            hip: m.node("BB_HIP")?,
            head: m.node("BB_ATAMA")?,
            feet: [m.node("BB_ASHI3_L")?, m.node("BB_ASHI3_R")?],
            hands: [m.node("BB_HAND_L")?, m.node("BB_HAND_R")?],
            chest: m.node("BB_MUNE")?,
            joints: Joints::new(m)?,
            m,
        };
        let own: Vec<(usize, String)> =
            f.m.names.iter().enumerate().filter_map(|(i, n)| Some((i, n.strip_prefix("own/")?.to_owned()))).collect();
        let has = |s: &str| own.iter().find(|(_, n)| n.contains(s)).map(|x| x.0);
        let mut kit = Kit { stand: f.motion(has("STAND").context("no stance")?)?, ..Default::default() };
        let world = f.m.world(Mat4::IDENTITY, &[(kit.stand.clip, 0.)])?;
        kit.size = f.joints.size(f.m, &world);
        for (out, way) in kit.walk.iter_mut().zip(["F", "B", "L", "R"]) {
            // Some fighters only walk the common way.
            let own = own[..own.len().min(12)].iter().find(|(_, n)| {
                n.split_once("WALK_")
                    .is_some_and(|(_, w)| w == way || w.strip_prefix(way).is_some_and(|w| w.starts_with('_')))
            });
            *out = match own {
                Some((i, _)) => f.motion(*i)?,
                None => f.named(&format!("C00_WALK_{way}_STE"))?,
            };
        }

        // The strikes come first in a fighter's list, the grabs after them.
        let end =
            own.iter().position(|(_, n)| n.contains("C00_TUKAMI_NEW") || n.contains("COMB_")).unwrap_or(own.len());
        let mut found: Vec<Motion> = vec![];
        let end = end.clamp(24.min(own.len()), 40.min(own.len()));
        for (k, (i, name)) in own.iter().enumerate() {
            // A boxer has their right hand's among the combinations.
            if k >= end && found.iter().any(|m: &Motion| m.strike.is_some_and(|s| s.limb == 1)) {
                break;
            }
            let pair = name.ends_with("_N") || name.ends_with("_Y") || name.contains("_N_") || name.contains("_Y_");
            if pair || OTHER.iter().any(|o| name.contains(o)) {
                continue;
            }
            let motion = f.motion(*i)?;
            // A fist that is no farther than in the stance strikes nothing.
            if (20..90).contains(&motion.ticks)
                && motion.strike.is_some_and(|s| s.reach > 0.62 && (8..=40).contains(&s.tick))
            {
                found.push(motion);
            }
        }
        for (button, strikes) in kit.strikes.iter_mut().enumerate() {
            for (way, level) in LEVELS.into_iter().enumerate() {
                let of = |m: &&Motion, limb: usize| m.strike.is_some_and(|s| s.limb == limb);
                let at = |m: &&Motion| m.strike.is_some_and(|s| s.level() == level);
                // The button's limb at this height, any height, the other side's limb, whatever there is.
                let pick = (found.iter().find(|m| of(m, button) && at(m)))
                    .or_else(|| found.iter().filter(|m| of(m, button)).nth(way))
                    .or_else(|| found.iter().find(|m| of(m, button)))
                    .or_else(|| found.iter().find(|m| of(m, button ^ 1) && at(m)))
                    .or_else(|| found.iter().find(|m| of(m, button ^ 1)))
                    // One who never kicks has that side's punches there.
                    .or_else(|| found.iter().filter(|m| of(m, button % 2)).nth(way))
                    .or_else(|| found.iter().rfind(|m| of(m, button % 2)))
                    .or_else(|| found.first());
                strikes[way] = pick.with_context(|| format!("no strikes in {}", f.m.file))?.clone();
            }
        }

        kit.reach = f.named("C00_TUKAMI_NEW_NEW")?;
        let pairs: Vec<(usize, usize)> =
            f.m.names
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    let not = [
                        "_E_N", "WALL", "PUSH", "OSHI", "HIKIZURI", "HAJIKI", "END", "KABE", "HAIGO", "DOWN", "ATE",
                        "SABAKI",
                    ];
                    !not.iter().any(|x| n.contains(x))
                })
                .filter_map(|(i, n)| {
                    let other = match n.strip_suffix("_N") {
                        Some(n) => format!("{n}_Y"),
                        None => n.replacen("_N_", "_Y_", 1),
                    };
                    (other != *n).then(|| f.index(&other).map(|y| (i, y))).flatten()
                })
                .collect();
        for (a, b) in pairs {
            if kit.throws.len() == 3 {
                break;
            }
            let (long, other) = (f.m.secs(a)?, f.m.secs(b)?);
            if !(0.8..5.5).contains(&long) || (long - other).abs() > 0.8 {
                continue;
            }
            let pair = [f.motion(a)?, f.motion(b)?];
            // Face to face at the start, and it ends with the victim on the floor.
            let apart = pair[0].root(0) - pair[1].root(0);
            if (0.4..1.4).contains(&apart.y)
                && apart.x.abs() < 0.4
                && pair[1].lying.is_some()
                && pair[0].lying.is_none()
            {
                kit.throws.push(pair);
            }
        }

        kit.guard = [f.named("C00_GUARD_HI_IDLE_NEW")?, f.named("C00_GUARD_LOW_IDLE_NEW")?];
        for (i, level) in ["HI", "MID", "LOW"].into_iter().enumerate() {
            kit.block[i] = f.sides(["F", "L", "R"].map(|s| format!("C00_GUARD_{level}_{s}_M")))?;
        }
        for (i, part) in ["HEAD", "BODY", "LEG"].into_iter().enumerate() {
            kit.fall[i] = f.sides(["F", "L", "R"].map(|s| format!("C00_YARA_{part}_{s}_D")))?;
            if i < 2 {
                kit.hurt[i] = f.sides(["F", "L", "R"].map(|s| format!("C00_YARA_{part}_{s}_M")))?;
                kit.stagger[i] = f.sides(["F", "L", "R"].map(|s| format!("C00_YARA_{part}_{s}_L")))?;
            }
        }
        kit.hurt[2] = f.sides(["LEG_F", "L_LEG_L", "LEG_R"].map(|s| format!("C00_YARA_{s}_M")))?;
        kit.stagger[2] = f.sides(["F", "L", "R"].map(|s| format!("C00_YARA_L_LEG_{s}_L")))?;
        kit.down = [f.named("C00_DOWN_AO_IDEL")?, f.named("C00_DONW_UTU_IDLE")?];
        kit.rise = [f.named("C00_AO_OKI")?, f.named("C00_UTU_OKI")?];
        kit.intro = has("_START").map_or_else(|| Ok(kit.stand.clone()), |i| f.motion(i))?;
        kit.win = has("_WIN").map_or_else(|| Ok(kit.stand.clone()), |i| f.motion(i))?;
        Ok(kit)
    }
}
