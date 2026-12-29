//! A fighter's nodes from tick to tick: each motion blended into the next, and the head on the opponent.
use crate::{
    fight::{Act, Player},
    model::{Bones, Model},
};
use anyhow::Result;
use glam::{Mat4, Vec3};

const BEHIND: f32 = 2.2; // the head does not follow who is farther round

/// The chest, the neck and the head.
pub fn watchers(m: &Model) -> Result<[usize; 3]> {
    Ok([m.node("BB_MUNE")?, m.node("BB_KUBI")?, m.node("BB_ATAMA")?])
}

/// A fighter's nodes as last shown, blended into the next motion.
#[derive(Clone, Default)]
pub struct Last {
    serial: u32,
    from: Vec<Mat4>,
    /// Before the head turns to the opponent.
    pub shown: Vec<Mat4>,
    /// Where the head looks, and how much of the way it has turned there.
    aim: Vec3,
    watch: f32,
    /// Where the opponent's head is from theirs, and whether they follow it.
    #[cfg(test)]
    pub wants: Vec3,
    #[cfg(test)]
    pub sees: bool,
}

impl Last {
    /// The next picture, over a floor at zero. `foe`: the opponent's head. The motion's clip was read before.
    pub fn next(&mut self, bones: &Bones, nodes: [usize; 3], p: &Player, foe: Vec3) -> Vec<Mat4> {
        let place = Mat4::from_translation(Vec3::new(p.base.x, 0., p.base.y)) * Mat4::from_rotation_y(p.turn);
        let mut world = bones.world(place, &[(p.motion.clip, p.tick as f32 / 60.)]);
        if self.serial != p.serial {
            self.serial = p.serial;
            self.from = std::mem::take(&mut self.shown);
        }
        let mix = p.mix();
        if mix >= 1. {
            self.from.clear(); // or a motion that starts over would come from there again
        } else if self.from.len() == world.len() {
            let pushed = Mat4::from_translation(Vec3::new(p.pushed.x, 0., p.pushed.y));
            let from: Vec<Mat4> = self.from.iter().map(|w| pushed * *w).collect();
            world = bones.blend(&from, &world, mix);
        }
        let first = self.shown.is_empty() && self.from.is_empty();
        self.shown.clone_from(&world);
        let from = world[nodes[2]].w_axis.truncate();
        let chest = world[nodes[0]].z_axis.truncate();
        // The chin stays a little down.
        let aim = ((foe - from).normalize_or(chest) - Vec3::Y * 0.1).normalize_or(Vec3::Z);
        let ready = matches!(
            p.act,
            Act::Stand | Act::Walk(_) | Act::Guard(_) | Act::Block | Act::Strike | Act::Reach | Act::Rise(_)
        );
        let sees = p.hp > 0 && ready && chest.angle_between(aim) < BEHIND;
        let ease = if first { 1. } else { 0.25 };
        self.aim = self.aim.lerp(aim, ease).normalize_or(aim);
        self.watch += (f32::from(u8::from(sees)) - self.watch) * ease;
        #[cfg(test)]
        {
            (self.wants, self.sees) = (aim, sees);
        }
        bones.watch(&mut world, nodes, self.aim, self.watch);
        world
    }
    /// Moved with the ground they stand on.
    pub fn shift(&mut self, by: Vec3) {
        self.shown.iter_mut().for_each(|m| m.w_axis += by.extend(0.));
    }
}
