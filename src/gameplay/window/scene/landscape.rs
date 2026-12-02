use super::{Camera, Mesh, Point, Vec3, rgb, shade};
use crate::gameplay::map::{Arena, CELL, COLS, ROWS};
use std::sync::LazyLock;
use std::f32::consts::TAU;

const STEEL: u32 = rgb(66, 78, 74);
fn vertex(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}
fn tile(m: &mut Mesh, x: f32, y: f32, z: f32, w: f32, d: f32, c: u32) {
    m.face(
        &[
            vertex(x, y, z),
            vertex(x + w, y, z),
            vertex(x + w, y + d, z),
            vertex(x, y + d, z),
        ],
        c,
    );
}
fn frustum(
    m: &mut Mesh,
    p: Point,
    bottom: f32,
    top: f32,
    r1: f32,
    r2: f32,
    n: usize,
    start: f32,
    color: u32,
) {
    let at = |i: usize, r: f32, z: f32| {
        let t = i as f32 * TAU / n as f32 + start;
        vertex(p.x + r * t.cos(), p.y + r * t.sin(), z)
    };
    for i in 0..n {
        let a = at(i, r1, bottom);
        let b = at(i + 1, r1, bottom);
        let c = at(i + 1, r2, top);
        let d = at(i, r2, top);
        let t = (i as f32 + 0.5) * TAU / n as f32 + start;
        m.face(
            &[a, b, c, d],
            shade(color, 0.78 - 0.18 * t.cos() - 0.13 * t.sin()),
        );
        if r2 > 0. {
            m.face(&[d, c, Vec3::at(p, top)], shade(color, 1.06));
        }
    }
}
fn block(m: &mut Mesh, p: Point, z: f32, w: f32, d: f32, h: f32, c: u32) {
    let (x, y) = (p.x - w / 2., p.y - d / 2.);
    let a = vertex(x, y, z);
    let b = vertex(x + w, y, z);
    let e = vertex(x, y + d, z);
    let f = vertex(x + w, y + d, z);
    let lift = vertex(0., 0., h);
    let (aa, bb, ee, ff) = (a.add(lift), b.add(lift), e.add(lift), f.add(lift));
    m.face(&[a, b, bb, aa], shade(c, 0.91));
    m.face(&[b, f, ff, bb], shade(c, 0.61));
    m.face(&[e, f, ff, ee], shade(c, 0.78));
    m.face(&[e, a, aa, ee], shade(c, 0.95));
    m.face(&[aa, bb, ff, ee], c);
}
pub(super) fn ring(m: &mut Mesh, p: Point, r: f32, z: f32, width: f32, color: u32) {
    let steps = 28;
    let at = |i: usize, r: f32| {
        let a = i as f32 * TAU / steps as f32;
        vertex(p.x + a.cos() * r, p.y + a.sin() * r, z)
    };
    for i in 0..steps {
        m.face(
            &[
                at(i, r),
                at(i + 1, r),
                at(i + 1, r - width),
                at(i, r - width),
            ],
            color,
        );
    }
}
pub(super) fn shadow(m: &mut Mesh, p: Point, r: f32) {
    let p = p + Point::at(r * 0.18, r * 0.25);
    for i in 0..12 {
        let at = |j| {
            let a = j as f32 * TAU / 12.;
            vertex(p.x + a.cos() * r, p.y + a.sin() * r * 0.7, 0.42)
        };
        m.face(&[Vec3::at(p, 0.42), at(i), at(i + 1)], rgb(109, 102, 87));
    }
}
struct MapFace {
    vertices: [Vec3; 4],
    count: usize,
    color: u32,
}

struct Scenery {
    backdrop: MapFace,
    chunks: Vec<Vec<MapFace>>,
}

const CHUNK: usize = 8;
const CHUNK_COLS: usize = COLS.div_ceil(CHUNK);
const CHUNK_ROWS: usize = ROWS.div_ceil(CHUNK);

impl Scenery {
    fn load(mut data: &[u8]) -> Self {
        let mut backdrop = None;
        let mut chunks: Vec<Vec<MapFace>> = (0..CHUNK_COLS*CHUNK_ROWS).map(|_| Vec::new()).collect();
        while !data.is_empty() {
            let count = data[0] as usize;
            assert!((3..=4).contains(&count));
            let mut face = MapFace { count, color: rgb(data[1], data[2], data[3]), vertices: [Vec3::default(); 4] };
            data = &data[4..];
            for v in &mut face.vertices[..count] {
                let mut coords = data[..12].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
                *v = Vec3::new(coords.next().unwrap(),coords.next().unwrap(),coords.next().unwrap());
                data = &data[12..];
            }
            if backdrop.is_none() {
                backdrop = Some(face);
            } else {
                let center = face.vertices[0];
                let ix = (center.x / (CELL * CHUNK as f32)) as usize;
                let iy = (center.y / (CELL * CHUNK as f32)) as usize;
                chunks[iy.min(CHUNK_ROWS-1)*CHUNK_COLS+ix.min(CHUNK_COLS-1)].push(face);
            }
        }
        Self { backdrop: backdrop.expect("map backdrop"), chunks }
    }
}

static WEST: LazyLock<Scenery> = LazyLock::new(|| Scenery::load(include_bytes!("../../../../assets/maps/west.mesh")));
static EAST: LazyLock<Scenery> = LazyLock::new(|| Scenery::load(include_bytes!("../../../../assets/maps/east.mesh")));

pub(super) fn terrain(m: &mut Mesh, camera: Camera, arena: Arena) {
    let map = match arena { Arena::West => &*WEST, Arena::East => &*EAST };
    let background = &map.backdrop;
    m.face(&background.vertices[..background.count], background.color);
    let span = CELL * CHUNK as f32;
    for (i, details) in map.chunks.iter().enumerate() {
        let col = (i % CHUNK_COLS) * CHUNK;
        let row = (i / CHUNK_COLS) * CHUNK;
        let center = Point::at(col as f32*CELL + span/2., row as f32*CELL + span/2.);
        if !camera.visible(center, span + 160.) { continue; }
        for y in row..(row+CHUNK).min(ROWS) {
            for x in col..(col+CHUNK).min(COLS) {
                if arena.floor(x,y) {
                    tile(m, x as f32*CELL, y as f32*CELL, 0., CELL, CELL, arena.floor_color(x,y));
                }
            }
        }
        for face in details {
            m.face(&face.vertices[..face.count],face.color);
        }
    }
}

pub(super) fn nexus(m: &mut Mesh, p: Point, accent: u32, time: f32) {
    block(m,p,0.5,79.,63.,5.,rgb(118,116,103));
    block(m,p,5.5,67.,49.,33.,STEEL);
    block(m,p,38.5,70.,52.,3.,rgb(111,116,99));
    for j in 0..9 {
        block(m,p+Point::at(-23.+j as f32*5.,0.),41.5,2.5,27.,2.,rgb(52,57,53));
    }
    block(m,p+Point::at(0.,25.),14.,40.,2.,13.,rgb(33,42,42));
    for j in 0..4 {block(m,p+Point::at(-14.+j as f32*9.,26.),18.,5.,2.,4.,accent);}
    let mast=p+Point::at(25.,-15.);
    frustum(m,mast,41.,67.,2.,1.4,6,0.,STEEL);
    frustum(m,mast,66.,71.,3.,3.,8,0.,shade(accent,0.82+0.18*(time*3.).sin()));
}
