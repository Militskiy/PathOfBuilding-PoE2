//! Render the same egui draw list without capturing a screen or opening a window.
use eframe::egui::{
    epaint::{ImageData, Primitive},
    *,
};
use std::collections::HashMap;

pub(super) fn raster(ctx: &Context, mut full: FullOutput, w: u32, h: u32) -> image::RgbImage {
    let scale = full.pixels_per_point;
    let primitives = ctx.tessellate(full.shapes, scale);
    let mut textures: HashMap<TextureId, ColorImage> = HashMap::new();
    for (id, updates) in full.textures_delta.set.drain() {
        for delta in updates {
            let ImageData::Color(im) = delta.image;
            if let Some([x, y]) = delta.pos {
                let t = textures.get_mut(&id).unwrap();
                for j in 0..im.size[1] {
                    for i in 0..im.size[0] {
                        t[(x + i, y + j)] = im[(i, j)];
                    }
                }
            } else {
                textures.insert(id, (*im).clone());
            }
        }
    }
    let mut pixels = image::RgbImage::new(w, h);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
    for prim in primitives {
        if let Primitive::Mesh(mesh) = prim.primitive {
            let tex = &textures[&mesh.texture_id];
            for tri in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| {
                    let mut vertex = mesh.vertices[i as usize];
                    vertex.pos = Pos2::ZERO + vertex.pos.to_vec2() * scale;
                    vertex
                });
                let clip = Rect::from_points(&[a.pos, b.pos, c.pos])
                    .intersect(Rect::from_min_max(
                        pos2(prim.clip_rect.min.x * scale, prim.clip_rect.min.y * scale),
                        pos2(prim.clip_rect.max.x * scale, prim.clip_rect.max.y * scale),
                    ))
                    .intersect(screen);
                let det = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
                let ab = b.pos - a.pos;
                let ac = c.pos - a.pos;
                let area = det(ab, ac);
                if area.abs() < 0.00001 {
                    continue;
                }
                for y in clip.min.y.floor() as u32..clip.max.y.ceil() as u32 {
                    for x in clip.min.x.floor() as u32..clip.max.x.ceil() as u32 {
                        let ap = pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
                        let v = det(ap, ac) / area;
                        let t = det(ab, ap) / area;
                        let u = 1. - v - t;
                        if v < 0. || t < 0. || u < 0. {
                            continue;
                        }
                        let uv = a.uv + (b.uv - a.uv) * v + (c.uv - a.uv) * t;
                        let [tw, th] = tex.size;
                        let color = tex[(
                            ((uv.x * tw as f32) as usize).min(tw - 1),
                            ((uv.y * th as f32) as usize).min(th - 1),
                        )];
                        let sample = |i: usize| {
                            (u * a.color[i] as f32 + v * b.color[i] as f32 + t * c.color[i] as f32)
                                * color[i] as f32
                                / 255.
                        };
                        let inv = 1. - sample(3) / 255.;
                        let dest = pixels.get_pixel_mut(x, y);
                        for i in 0..3 {
                            dest[i] = (sample(i) + dest[i] as f32 * inv).round() as u8;
                        }
                    }
                }
            }
        }
    }

    pixels
}
