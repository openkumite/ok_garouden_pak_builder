//! The rules with made-up motions, then every fighter and arena of a built pak (OK_GAROUDEN_PAK).
use super::*;
use fight::{Act, Phase};
use glam::Vec2;
use kumite_sdk::{Call, button::*};
use moves::{Level, Lying, Motion, Strike};

/// A motion of so many ticks that goes so far ahead.
fn motion(clip: usize, ticks: u32, ahead: f32) -> Motion {
    let n = ticks.div_ceil(2);
    let root = (0..=n).map(|k| Vec2::new(0., ahead * k as f32 / n as f32)).collect();
    Motion { clip, ticks, root, ..Default::default() }
}
fn kit() -> Kit {
    let strike = |clip, limb, height| Motion {
        strike: Some(Strike { tick: 16, reach: 0.8, height, limb, hook: false }),
        ..motion(clip, 46, 0.4)
    };
    let lying = Some(Lying { back: true, turn: 0. });
    let side = |clip: usize, ticks, ahead| [0, 1, 2].map(|k| motion(clip + k, ticks, ahead));
    let fall = [0, 1, 2].map(|k| Motion { lying, ..motion(60 + k, 50, -1.2) });
    let mut thrower = motion(80, 120, 0.);
    thrower.root.iter_mut().for_each(|r| r.y = 0.93);
    Kit {
        stand: motion(0, 60, 0.),
        walk: [motion(1, 48, 2.), motion(2, 52, -1.6), motion(3, 40, 0.), motion(4, 40, 0.)],
        strikes: [0, 1, 2, 3].map(|b| [(1.4, 0), (1., 1), (0.6, 2)].map(|(h, w)| strike(10 + b * 3 + w, b, h))),
        reach: strike(30, 0, 1.3),
        throws: vec![[thrower, Motion { lying, ..motion(81, 120, 0.) }]],
        guard: [motion(5, 50, 0.), motion(6, 50, 0.)],
        block: [0, 1, 2].map(|k| side(40 + k * 3, 50, 0.)),
        hurt: [0, 1, 2].map(|k| side(50 + k * 3, 50, -0.6)),
        stagger: [0, 1, 2].map(|k| side(50 + k * 3, 100, -0.6)),
        fall: [fall.clone(), fall.clone(), fall],
        down: [motion(70, 60, 0.), motion(71, 60, 0.)],
        rise: [motion(72, 60, 0.), motion(73, 60, 0.)],
        intro: motion(74, 60, 1.),
        win: motion(75, 60, 0.),
    }
}
/// A fight with both at arm's length.
fn close() -> Fight {
    let mut f = Fight::new([kit(), kit()], vec![square(6., 6.)], true);
    f.players[0].base.x = -0.45;
    f.players[1].base.x = 0.45;
    f
}
fn run(f: &mut Fight, ticks: u32, pads: [u16; 2]) {
    (0..ticks).for_each(|_| f.tick(pads));
}

#[test]
fn a_strike_lands_and_guards_hold_at_their_height() {
    // Button with direction, the other's pad, whether it is guarded.
    for (strike, pad, guarded) in [
        (1, 0, false),
        (1, RIGHT, true),
        (1, RIGHT | DOWN, false),
        (DOWN | 4, RIGHT, false),
        (DOWN | 4, RIGHT | DOWN, true),
        (RIGHT | 2, RIGHT, true),
        (RIGHT | 2, RIGHT | DOWN, true),
    ] {
        let mut f = close();
        f.tick([strike, pad]);
        run(&mut f, 24, [0, pad]);
        let foe = &f.players[1];
        assert_eq!(
            (foe.act, foe.hp == fight::HP),
            if guarded { (Act::Block, true) } else { (Act::Hurt, false) },
            "{strike} {pad}"
        );
        assert_eq!(f.impact.map(|i| i.blocked), Some(guarded));
    }
    let mut far = Fight::new([kit(), kit()], vec![square(6., 6.)], true);
    far.players[1].base.x = 3.;
    far.tick([1, 0]);
    run(&mut far, 60, [0; 2]);
    assert_eq!((far.players[1].hp, far.players[0].act), (fight::HP, Act::Stand));
}

#[test]
fn three_hits_knock_down_and_the_fallen_get_up() {
    let mut f = close();
    for button in [1, 2, 4] {
        f.tick([button, 0]);
        run(&mut f, 26, [0; 2]);
    }
    assert!(matches!(f.players[1].act, Act::Fall | Act::Down(true)), "{:?}", f.players[1].act);
    let hp = f.players[1].hp;
    f.tick([8, 0]);
    run(&mut f, 30, [0; 2]);
    assert_eq!(f.players[1].hp, hp, "no strikes on the fallen");
    run(&mut f, 200, [0; 2]);
    assert!(f.players.iter().all(|p| p.act == Act::Stand && p.combo == 0));
    // They look at each other again.
    let ahead = fight::turned(Vec2::Y, f.players[1].turn);
    assert!(ahead.dot((f.players[0].pos() - f.players[1].pos()).normalize()) > 0.99);
}

#[test]
fn both_punches_throw_and_break_throws() {
    let mut f = close();
    f.tick([3, 0]);
    run(&mut f, 20, [0, RIGHT]); // a guard does not help
    assert_eq!([f.players[0].act, f.players[1].act], [Act::Throw(true), Act::Throw(false)]);
    assert!((f.gap() - 0.93).abs() < 0.01, "the pair keeps its distance: {}", f.gap());
    let mut broken = close();
    broken.tick([3, 0]);
    run(&mut broken, 18, [0; 2]);
    broken.tick([0, 3]);
    assert_eq!(broken.players[1].act, Act::Block);
    run(&mut f, 80, [0; 2]);
    assert_eq!(f.players[1].hp, fight::HP - 20);
    run(&mut broken, 150, [0; 2]);
    assert_eq!(broken.players[1].hp, fight::HP);
}

#[test]
fn walls_hold_and_rounds_end() {
    let room = vec![
        vec![[-3., -3.], [-3., 3.], [3., 3.], [3., -3.]],
        vec![[-2., -0.5], [-2., 0.5], [-1.5, 0.5], [-1.5, -0.5]],
    ];
    let mut f = Fight::new([kit(), kit()], room, false);
    assert_eq!(f.phase, Phase::Intro);
    f.tick([1, 0]);
    run(&mut f, 110, [0; 2]);
    assert_eq!(f.phase, Phase::Fight);
    run(&mut f, 200, [LEFT, RIGHT]);
    let [a, b] = [0, 1].map(|i| f.players[i].pos());
    assert!(a.x > -1.5 && b.x > 2.6 && b.x < 2.7, "stopped by the post and the wall: {a} {b}");
    f.players[1].hp = 40;
    run(&mut f, 62 * 60, [0; 2]);
    assert_eq!(f.wins, [1, 0], "more health at time up");
    assert_eq!((f.round, f.players[1].hp), (2, fight::HP));
}

#[test]
fn the_computer_finishes_a_match() {
    let mut f = Fight::new([kit(), kit()], vec![square(6., 6.)], false);
    let mut cpu = [Cpu::new(1), Cpu::new(2)];
    for _ in 0..60 * 60 * 6 {
        let pads = [cpu[0].pad(&f, 0), cpu[1].pad(&f, 1)];
        f.tick(pads);
        assert!(f.players.iter().all(|p| p.pos().is_finite() && p.pos().abs().max_element() < 6.));
        if f.finished() {
            return;
        }
    }
    panic!("no winner: {:?}", f.wins);
}

/// The game with the pak's files; nothing is shown.
fn on_pak() -> Option<Garouden> {
    let file = std::fs::File::open(std::env::var_os("OK_GAROUDEN_PAK")?).unwrap();
    let mut pak = kumite_pak::Pak::open(std::io::BufReader::new(file)).unwrap();
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::MusicFile(m) => pak.exists(m.path).then(Vec::new),
        Call::Mesh { vertices, .. } | Call::MeshMove { vertices, .. } => {
            assert!(vertices.as_chunks::<4>().0.iter().all(|v| f32::from_le_bytes(*v).is_finite()));
            Some(vec![])
        }
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    Some(Garouden::open().unwrap())
}

/// A share of the fighters, so the shares run at the same time.
fn fighters(share: usize) {
    let Some(mut g) = on_pak() else { return };
    assert_eq!((g.index.fighters.len(), g.index.arenas.len()), (41, 25));
    for id in (0..41).filter(|i| i % 4 == share) {
        let name = g.index.fighters[id].name();
        assert_ne!(name, "?");
        for costume in 0..g.index.fighters[id].costumes.len() {
            g.picks[0] = Pick { id, costume };
            g.pictures().unwrap();
            g.view.load(0, &g.index.fighters[id], costume).unwrap();
        }
        let m = g.view.fighters[0].as_mut().unwrap();
        let kit = Kit::new(m).unwrap();
        println!("{name}: {} throws", kit.throws.len());
        for (way, level) in moves::LEVELS.iter().enumerate() {
            for (b, k) in kit.strikes.iter().map(|k| &k[way]).enumerate() {
                let s = k.strike.unwrap();
                println!("  {b} {level:?} {} {s:?} {}", m.names[k.clip], s.damage());
            }
        }
        assert!(!kit.throws.is_empty(), "{name} throws no one");
        assert!((kit.walk[0].root(1000).y - kit.walk[0].root(0).y) > 1., "{name} walks ahead");
        assert!((kit.walk[1].root(1000).y - kit.walk[1].root(0).y) < -1., "{name} walks back");
        assert!(kit.walk[2].root(1000).x > 0.3 && kit.walk[3].root(1000).x < -0.3, "{name} sidesteps");
        assert!(kit.strikes[0][0].strike.unwrap().level() != Level::Low);
        assert!(kit.fall.iter().flatten().all(|m| m.lying.is_some()), "{name} falls");
        assert!(kit.down[0].lying.unwrap().back && !kit.down[1].lying.unwrap().back);
        for clip in 0..m.names.len() {
            let secs = m.secs(clip).unwrap();
            assert!(m.world(glam::Mat4::IDENTITY, &[(clip, secs / 2.)]).unwrap().iter().all(|w| w.is_finite()));
        }
    }
}
#[test]
fn fighters_1() {
    fighters(0);
}
#[test]
fn fighters_2() {
    fighters(1);
}
#[test]
fn fighters_3() {
    fighters(2);
}
#[test]
fn fighters_4() {
    fighters(3);
}

#[test]
fn a_match_in_every_arena() {
    let Some(mut g) = on_pak() else { return };
    g.mode = WATCH;
    for arena in 0..25 {
        g.arena = arena;
        g.picks = [Pick { id: arena, costume: 0 }, Pick { id: 40 - arena, costume: 0 }];
        g.go(Page::Loading);
        assert!(g.song.is_some(), "{} has a song", g.index.arenas[arena].id);
        for k in 0..900 {
            g.tick(&Input { pads: [u16::from(k == 5); 4], ..Default::default() }).unwrap();
            if k % 10 == 0 {
                g.draw([960., 540.]).unwrap();
            }
        }
        assert_eq!(g.page, Page::Battle);
    }
}
