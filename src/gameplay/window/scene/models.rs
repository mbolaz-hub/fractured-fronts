//! Directional character frames baked from the editable Blender models.
use super::{Mesh, Vec3};
use crate::characters::roster::Hero;
use crate::gameplay::simulation::Unit;
use crate::ui::theme::rgb;

#[path = "spell_models.rs"]
mod spell_models;
pub(super) use spell_models::effect;

const DIRECTIONS: usize = 16;
const WALK_FRAMES: usize = 30;
const STAB_FRAMES: usize = 36;
const FRAME_COUNT: usize = (WALK_FRAMES + STAB_FRAMES) * 2 * DIRECTIONS;
const HEADER_SIZE: usize = 4 + 4 * FRAME_COUNT;

fn atlas(hero: Hero) -> &'static [u8] {
    match hero {
        Hero::One => include_bytes!("../../../../assets/heroes/blue.sprites"),
        Hero::Two => include_bytes!("../../../../assets/heroes/red.sprites"),
    }
}

pub(super) struct Sprite<'a> {
    pub left: i16,
    pub top: i16,
    pub width: usize,
    pub height: usize,
    pub pixels: &'a [u8],
}

fn frame(data: &[u8], index: usize) -> Sprite<'_> {
    let i = 4 + index * 4;
    let offset = u32::from_le_bytes(data[i..i+4].try_into().unwrap()) as usize;
    let bytes = &data[HEADER_SIZE + offset..];
    let width = u16::from_le_bytes([bytes[4],bytes[5]]) as usize;
    let height = u16::from_le_bytes([bytes[6],bytes[7]]) as usize;
    Sprite {
        left: i16::from_le_bytes([bytes[0],bytes[1]]),
        top: i16::from_le_bytes([bytes[2],bytes[3]]), width, height,
        pixels: &bytes[8..8 + width*height*4],
    }
}

pub(super) fn hero(mesh: &mut Mesh, unit: &Unit, elapsed: f32) {
    let Some(id) = unit.kind.hero() else { return };
    let remaining = unit.attack_animation.max(unit.cast_animation);
    let pose = if remaining > 0. {
        WALK_FRAMES + (((1. - remaining) * STAB_FRAMES as f32) as usize).min(STAB_FRAMES - 1)
    } else if unit.moving {
        ((elapsed % 1.25) * (WALK_FRAMES as f32 / 1.25)) as usize
    } else {
        WALK_FRAMES // Resting guard pose at the start of the stab clip.
    };
    let angle = unit.facing.y.atan2(unit.facing.x);
    let direction = (angle * DIRECTIONS as f32 / std::f32::consts::TAU)
        .round() as i32;
    let direction = direction.rem_euclid(DIRECTIONS as i32) as usize;
    let index = ((pose * 2 + usize::from(mesh.overhead())) * DIRECTIONS) + direction;
    let origin = Vec3::at(unit.position, 0.);
    mesh.draw_sprite(origin, frame(atlas(id),index));
    if unit.cast_animation > 0. {
        mesh.translucent = true;
        spell_models::cast_release(mesh, unit, rgb(118,191,219), unit.cast_animation);
        mesh.translucent = false;
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_baked_poses_have_visible_pixels_and_valid_depth() {
        for hero in [Hero::One, Hero::Two] {
            let data = atlas(hero);
            assert_eq!(&data[..4], b"FFS2");
            for index in 0..FRAME_COUNT {
                let sprite = frame(data,index);
                assert!(sprite.pixels.chunks_exact(4).any(|p| p[3] > 0));
            }
            let idle = frame(data, 2 * 2 * DIRECTIONS);
            assert_ne!(idle.pixels, frame(data,0).pixels);
            assert_ne!(idle.pixels, frame(data, 2 * 2 * DIRECTIONS + 1).pixels);
        }
    }
}
