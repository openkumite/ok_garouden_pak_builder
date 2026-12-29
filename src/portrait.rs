//! Portraits for the fighters that the disc has none of, drawn from their own models in their own stance.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use gltf::{Gltf, Node, animation::util::ReadOutputs};
use image::{Rgba, RgbaImage, imageops};
use std::io::Cursor;

/// As large as the disc's.
const SIZE: [u32; 2] = [256, 512];
const TALL: f32 = 1.6; // metres in its height
/// Where the head is in it, as in the disc's. The game's `HEAD` cuts the small faces from here.
const HEAD: [f32; 2] = [0.5, 0.325];

/// Every node's place in the first moment of the fighter's stance.
fn stance(glb: &Gltf, blob: &[u8], place: Mat4) -> Result<Vec<Mat4>> {
    let mut local: Vec<_> = glb.nodes().map(|n| n.transform().decomposed()).collect();
    let clip = glb.animations().find(|a| a.name().is_some_and(|n| n.ends_with("_STAND_IDLE"))).context("no stance")?;
    for c in clip.channels() {
        let l = local.get_mut(c.target().node().index()).context("broken clip")?;
        match c.reader(|_| Some(blob)).read_outputs().context("no keys")? {
            ReadOutputs::Translations(mut v) => l.0 = v.next().context("no key")?,
            ReadOutputs::Rotations(v) => l.1 = v.into_f32().next().context("no key")?,
            ReadOutputs::Scales(mut v) => l.2 = v.next().context("no key")?,
            ReadOutputs::MorphTargetWeights(_) => {}
        }
    }
    let mut world = vec![place; local.len()];
    let mut open: Vec<(Node, Mat4)> = glb.scenes().flat_map(|s| s.nodes()).map(|n| (n, place)).collect();
    while let Some((node, parent)) = open.pop() {
        let (t, r, s) = local[node.index()];
        let at = parent * Mat4::from_scale_rotation_translation(s.into(), Quat::from_array(r).normalize(), t.into());
        world[node.index()] = at;
        open.extend(node.children().map(|c| (c, at)));
    }
    Ok(world)
}

/// PNGs by costume, for the first player and the second, who looks the other way.
pub fn draw(file: &[u8], costumes: &[&str]) -> Result<Vec<Vec<u8>>> {
    let glb = Gltf::from_slice(file)?;
    let blob = glb.blob.as_deref().context("no GLB data")?;
    let head = glb.nodes().find(|n| n.name() == Some("BB_ATAMA")).context("no head")?.index();
    costumes.iter().map(|costume| one(&glb, blob, head, costume)).collect()
}

fn one(glb: &Gltf, blob: &[u8], head: usize, costume: &str) -> Result<Vec<u8>> {
    let world = stance(glb, blob, Mat4::from_rotation_y(0.75))?;
    let node = glb.nodes().find(|n| n.name() == Some(costume)).with_context(|| format!("no {costume}"))?;
    let (mesh, skin) = (node.mesh().context("no mesh")?, node.skin().context("no skin")?);
    let binds = skin.reader(|_| Some(blob)).read_inverse_bind_matrices().context("no bind pose")?;
    let bones: Vec<Mat4> =
        skin.joints().zip(binds).map(|(j, b)| world[j.index()] * Mat4::from_cols_array_2d(&b)).collect();
    // Twice as large, for smooth edges.
    let [w, h] = SIZE.map(|s| s * 2);
    let unit = h as f32 / TALL;
    let middle = world[head].w_axis.truncate() + Vec3::Y * 0.1;
    let mut out = RgbaImage::new(w, h);
    let mut depth = vec![f32::MIN; (w * h) as usize];
    for prim in mesh.primitives() {
        let read = prim.reader(|_| Some(blob));
        let picture = match prim.material().pbr_metallic_roughness().base_color_texture() {
            Some(t) => match t.texture().source().source() {
                gltf::image::Source::View { view, .. } => {
                    let bytes = blob.get(view.offset()..view.offset() + view.length()).context("texture range")?;
                    image::load_from_memory(bytes)?.to_rgba8()
                }
                gltf::image::Source::Uri { .. } => anyhow::bail!("a picture outside the model"),
            },
            None => RgbaImage::from_pixel(1, 1, Rgba([255; 4])),
        };
        let places = read.read_positions().context("no positions")?;
        let normals = read.read_normals().context("no normals")?;
        let uvs = read.read_tex_coords(0).context("no places in the picture")?.into_f32();
        let joints = read.read_joints(0).context("no joints")?.into_u16();
        let weights = read.read_weights(0).context("no weights")?.into_f32();
        let mut points = vec![];
        for ((((p, n), uv), j), weight) in places.zip(normals).zip(uvs).zip(joints).zip(weights) {
            let mut m = Mat4::ZERO;
            for (j, weight) in j.into_iter().zip(weight) {
                m += *bones.get(usize::from(j)).context("broken skin")? * weight;
            }
            let at = (m.transform_point3(p.into()) - middle) * unit;
            let light = m.transform_vector3(n.into()).normalize_or_zero().dot(Vec3::new(0.35, 0.55, 0.76));
            let at = Vec3::new(at.x + HEAD[0] * w as f32, HEAD[1] * h as f32 - at.y, at.z);
            points.push((at, uv, 0.5 + 0.55 * light.max(0.)));
        }
        let faces: Vec<u32> = read.read_indices().context("no triangles")?.into_u32().collect();
        for face in faces.as_chunks::<3>().0 {
            let mut t = [points.first().copied().context("no points")?; 3];
            for (t, i) in t.iter_mut().zip(face) {
                *t = *points.get(*i as usize).context("broken triangles")?;
            }
            let [a, b, c] = t.map(|p| p.0);
            let area = (b - a).truncate().perp_dot((c - a).truncate());
            if area.abs() < 1e-6 {
                continue;
            }
            let (low, high) = (a.min(b).min(c).max(Vec3::ZERO), a.max(b).max(c));
            for y in low.y as u32..(high.y.max(0.).ceil() as u32).min(h) {
                for x in low.x as u32..(high.x.max(0.).ceil() as u32).min(w) {
                    let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.);
                    let part = |a: Vec3, b: Vec3| (a - p).truncate().perp_dot((b - p).truncate()) / area;
                    let k = [part(b, c), part(c, a), part(a, b)];
                    let mix = |v: [f32; 3]| k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
                    let (z, i) = (mix([a.z, b.z, c.z]), (y * w + x) as usize);
                    if k.iter().any(|k| *k < 0.) || z <= depth[i] {
                        continue;
                    }
                    let [u, v] = [0, 1].map(|n| mix(t.map(|p| p.1[n])).rem_euclid(1.));
                    let size = [picture.width(), picture.height()];
                    let [u, v] = [(u, size[0]), (v, size[1])].map(|(u, s)| ((u * s as f32) as u32).min(s - 1));
                    let Rgba([r, g, b, alpha]) = *picture.get_pixel(u, v);
                    if alpha < 128 {
                        continue;
                    }
                    depth[i] = z;
                    let light = mix(t.map(|p| p.2));
                    out.put_pixel(x, y, Rgba([r, g, b, 255].map(|v| (f32::from(v) * light) as u8)));
                    out.get_pixel_mut(x, y).0[3] = 255;
                }
            }
        }
    }
    ensure!(depth.iter().filter(|d| **d > f32::MIN).count() > depth.len() / 8, "an empty portrait of {costume}");
    let mut png = vec![];
    let mut small = imageops::resize(&out, SIZE[0], SIZE[1], imageops::FilterType::Triangle);
    if costume.ends_with("2P") {
        // Their backs would be to us.
        imageops::flip_horizontal_in_place(&mut small);
    }
    small.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(png)
}
