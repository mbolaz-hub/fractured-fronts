//! Small articulated character meshes, built in their own forward/side/up coordinates.
use super::{Mesh, Vec3};
use crate::characters::roster::Hero;
use crate::gameplay::simulation::Unit;
use crate::ui::theme::rgb;


#[path = "spell_models.rs"]
mod spell_models;
pub(super) use spell_models::effect;

type P = [f32; 3];

// An animated limb shears its vertices along their local forward axis.
struct Vertex {
    local: P,
    bend: f32,
    limb: u8,
}
struct Face {
    indices: [usize; 3],
    color: u32,
    limb: u8,
    normal: P,
    normal_delta: [f32; 2],
}
struct Model {
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
}

fn model(hero: Hero) -> &'static Model {
    use std::{collections::HashMap, sync::OnceLock};
    static MODELS: [OnceLock<Model>; 2] = [OnceLock::new(), OnceLock::new()];
    MODELS[hero as usize].get_or_init(|| {
        let bytes: &[u8] = match hero {
            Hero::One => include_bytes!("../../../../assets/blue.mesh"),
            Hero::Two => include_bytes!("../../../../assets/red.mesh"),
        };
        let count = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        let (points, triangles) = bytes[4..].split_at(count * 12);
        let mut vertices = Vec::with_capacity(count);
        let mut vertex_for_limb = HashMap::with_capacity(count);
        let faces = triangles.chunks_exact(10).map(|face| {
            let limb = face[9];
            let indices = std::array::from_fn(|i| {
                let source = u16::from_le_bytes([face[2*i], face[2*i+1]]) as usize;
                *vertex_for_limb.entry((limb, source)).or_insert_with(|| {
                    let local = std::array::from_fn(|axis| {
                        let start = source * 12 + axis * 4;
                        f32::from_le_bytes(points[start..start+4].try_into().unwrap())
                    });
                    let bend = match limb {
                        0 => 0.,
                        1 | 2 => (23. - local[2]).max(0.),
                        _ => (39. - local[2]).max(0.),
                    };
                    vertices.push(Vertex { local, limb, bend });
                    vertices.len() - 1
                })
            });
            let [a,b,c] = indices.map(|i| &vertices[i]);
            let difference = |p: &Vertex| -> P { std::array::from_fn(|i| p.local[i]-a.local[i]) };
            let (u,v) = (difference(b), difference(c));
            let normal = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]];
            // Only u.x and v.x vary with the pose, so their cross product is linear in swing.
            let (du,dv) = (b.bend-a.bend, c.bend-a.bend);
            let normal_delta = [u[2]*dv-du*v[2], du*v[1]-u[1]*dv];
            let color = rgb(face[8], face[7], face[6]); // 32-bit DIB channel order
            Face { indices, limb, color, normal, normal_delta }
        }).collect();
        Model { vertices, faces }
    })
}

thread_local! {
    static PROJECTED: std::cell::RefCell<Vec<Vec3>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn hero(mesh: &mut Mesh, unit: &Unit, elapsed: f32) {
    let Some(id) = unit.kind.hero() else { return };
    let gait = if unit.moving { (elapsed * 12.).sin() } else { 0. };
    let bob = gait.abs() * 0.65;
    let attack = unit.attack_animation * 0.35 + unit.cast_animation * 0.45;
    let swing = |limb: u8| match limb {
        0 => 0.,
        1 => -gait * 0.20,
        2 => gait * 0.20,
        _ if limb % 2 == 0 => attack - gait * 0.13,
        _ => attack + gait * 0.13,
    };
    let (dx,dy) = (unit.facing.x, unit.facing.y);
    let model = model(id);
    PROJECTED.with_borrow_mut(|projected| {
        projected.clear();
        projected.extend(model.vertices.iter().map(|v| {
            let [mut f,s,z] = v.local;
            f += v.bend * swing(v.limb);
            mesh.screen(Vec3::new(unit.position.x + (f*dx-s*dy),
                                  unit.position.y + (f*dy+s*dx), z+bob))
        }));
        let (light_x,light_y) = (0.31*dx-0.54*dy, -0.31*dy-0.54*dx);
        for face in &model.faces {
            let [nx,mut ny,mut nz] = face.normal;
            let motion = swing(face.limb);
            ny += motion * face.normal_delta[0];
            nz += motion * face.normal_delta[1];
            let len = (nx*nx+ny*ny+nz*nz).sqrt().max(0.001);
            let light = (light_x*nx + light_y*ny + 0.78*nz) / len;
            let [a,b,c] = face.indices.map(|i| projected[i]);
            mesh.triangle(a,b,c,super::shade(face.color,0.85+0.27*light));
        }
    });
    if unit.cast_animation > 0. {
        mesh.translucent = true;
        spell_models::cast_release(mesh, unit, rgb(118,191,219), unit.cast_animation);
        mesh.translucent = false;
    }
}
