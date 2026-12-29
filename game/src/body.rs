//! What of a fighter is solid: round limbs between the joints, as thick as their own model.
use crate::model::Model;
use anyhow::Result;
use glam::{Mat4, Vec2, Vec3};

/// The left side's limbs come before the right's.
const JOINTS: [&str; 16] = [
    "BB_HIP",
    "BB_MUNE",
    "BB_KUBI",
    "BB_ATAMA",
    "BB_UDE1_L",
    "BB_UDE2_L",
    "BB_HAND_L",
    "BB_UDE1_R",
    "BB_UDE2_R",
    "BB_HAND_R",
    "BB_ASHI1_L",
    "BB_ASHI2_L",
    "BB_ASHI3_L",
    "BB_ASHI1_R",
    "BB_ASHI2_R",
    "BB_ASHI3_R",
];
/// Four of the trunk, two of each arm, two of each leg.
pub const LIMBS: [(usize, usize); 12] =
    [(0, 1), (1, 2), (2, 3), (4, 7), (4, 5), (5, 6), (7, 8), (8, 9), (10, 11), (11, 12), (13, 14), (14, 15)];
const TRUNK: u16 = 0xf;
const ARMS: u16 = 0xf0;
/// Arms are held out only against the other's trunk.
pub const ALL: u16 = 0xfff;

pub type Pose = [Vec3; 16];
pub type Size = [f32; 12];

/// What is solid without the arms, and without the leg that strikes (2 left, 3 right).
pub fn without(limb: Option<usize>) -> u16 {
    let leg = match limb {
        Some(2) => 0x300,
        Some(3) => 0xc00,
        _ => 0,
    };
    ALL & !ARMS & !leg
}

pub struct Joints([usize; 16]);

impl Joints {
    pub fn new(m: &Model) -> Result<Self> {
        let mut nodes = [0; 16];
        for (n, name) in nodes.iter_mut().zip(JOINTS) {
            *n = m.node(name)?;
        }
        Ok(Self(nodes))
    }
    pub fn pose(&self, world: &[Mat4]) -> Pose {
        let mut pose = self.0.map(|n| world[n].w_axis.truncate());
        // The head's joint is under the skull.
        pose[3] = world[self.0[3]].transform_point3(Vec3::new(0., 9., 2.));
        pose
    }
    /// How thick each limb is around its bones, clothes and all.
    pub fn size(&self, m: &mut Model, world: &[Mat4]) -> Size {
        let pose = self.pose(world);
        let mut far = [const { vec![] }; 12];
        for p in m.points(world) {
            let away = LIMBS.map(|(a, b)| between([pose[a], pose[b]], [p, p]).length());
            if let Some(near) = (0..12).min_by(|a, b| away[*a].total_cmp(&away[*b])) {
                far[near].push(away[near]);
            }
        }
        far.map(|mut far| {
            far.sort_by(f32::total_cmp);
            far.get(far.len() * 7 / 10).copied().unwrap_or(0.).clamp(0.04, 0.3)
        })
    }
}

/// From the first line to the second, where they are nearest.
fn between([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> Vec3 {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, vv, uv) = (u.dot(u).max(1e-9), v.dot(v).max(1e-9), u.dot(v));
    let (uw, vw) = (u.dot(w), v.dot(w));
    let turn = uu * vv - uv * uv;
    let s = if turn > 1e-9 { ((uv * vw - uw * vv) / turn).clamp(0., 1.) } else { 0. };
    let t = ((uv * s + vw) / vv).clamp(0., 1.);
    let s = ((uv * t - uw) / uu).clamp(0., 1.);
    c + v * t - a - u * s
}

/// How far the second has to go this way over the floor to touch the first no more, `room` apart. Each: joints,
/// sizes, and which limbs are solid.
pub fn overlap(a: (&Pose, &Size, u16), b: (&Pose, &Size, u16), way: Vec2, room: f32) -> f32 {
    let way = Vec3::new(way.x, 0., way.y);
    let mut slide = 0f32;
    // Other places touch once they have moved: again.
    for _ in 0..3 {
        let mut more = 0f32;
        for (i, (p, q)) in LIMBS.into_iter().enumerate().filter(|(i, _)| a.2 >> i & 1 != 0) {
            for (j, (r, s)) in LIMBS.into_iter().enumerate().filter(|(j, _)| b.2 >> j & 1 != 0) {
                let arm = |k: usize| ARMS >> k & 1 != 0;
                let trunk = |k: usize| TRUNK >> k & 1 != 0;
                if arm(i) && !trunk(j) || arm(j) && !trunk(i) {
                    continue;
                }
                let gap = between([a.0[p], a.0[q]], [b.0[r] + way * slide, b.0[s] + way * slide]);
                let need = a.1[i] + b.1[j] + room;
                let along = gap.dot(way);
                let aside = gap.length_squared() - along * along;
                if gap.length_squared() < need * need {
                    more = more.max((need * need - aside).max(0.).sqrt() - along);
                }
            }
        }
        slide += more;
        if more < 0.002 {
            break;
        }
    }
    slide
}

#[test]
fn bodies_stand_apart_by_their_limbs() {
    let up = |x: f32| [0.9, 1.2, 1.4, 1.6].map(|y| Vec3::new(x, y, 0.));
    let pose = |x: f32| {
        let mut p = [Vec3::new(x, 1., 0.); 16];
        p[..4].copy_from_slice(&up(x));
        p
    };
    let size = [0.15; 12];
    let slide = |x: f32, y: f32| {
        let mut b = pose(x);
        b.iter_mut().for_each(|p| p.y += y);
        overlap((&pose(0.), &size, TRUNK), (&b, &size, TRUNK), Vec2::X, 0.)
    };
    assert!((slide(0.1, 0.) - 0.2).abs() < 0.01, "{}", slide(0.1, 0.));
    assert_eq!((slide(0.31, 0.), slide(0., 2.)), (0., 0.), "beside and over it");
    // A hand held out keeps the other's trunk away, not the other's hand.
    let mut a = pose(0.);
    (a[5], a[6]) = (Vec3::new(0.3, 1.2, 0.), Vec3::new(0.6, 1.2, 0.));
    let far = |solid| overlap((&a, &size, ALL), (&pose(0.7), &size, solid), Vec2::X, 0.);
    assert!((far(TRUNK) - 0.2).abs() < 0.01 && far(0x20) == 0.);
}
