use super::rect;
use crate::gameplay::{
    geometry::{Point, WORLD_HEIGHT, WORLD_WIDTH},
    simulation::{Game, Kind, PLAYER},
};
use crate::ui::{art, controls::fill, theme::rgb};
use windows_sys::Win32::{Foundation::{POINT, RECT}, Graphics::Gdi::HDC};

fn bounds(area: RECT) -> RECT {
    let width = ((area.right - area.left) / 5).clamp(130, 224) * 3 / 2;
    let height = ((width - 2*INSET) as f32 * WORLD_HEIGHT / WORLD_WIDTH).round() as i32 + 2*INSET;
    let left = area.right - width - 12;
    let mut bottom = area.bottom - 12;
    // Both heroes share the same four-slot HUD layout.
    if let Some((_, _, _, slot)) = super::hud_slots(area, crate::characters::roster::Hero::One).last() {
        if left <= slot.right { bottom = slot.top - 8; }
    }
    rect(left, bottom - height, width, height)
}

const INSET: i32 = 12;

fn project(map: RECT, p: Point) -> POINT {
    let axis = |v: f32, max: f32, lo: i32, hi: i32| {
        lo + INSET + ((v / max) * (hi - lo - 2 * INSET) as f32).round() as i32
    };
    POINT { x: axis(p.x, WORLD_WIDTH, map.left, map.right),
            y: axis(p.y, WORLD_HEIGHT, map.top, map.bottom) }
}

pub(super) fn world_at(area: RECT, mouse: POINT) -> Option<Point> {
    let m = bounds(area);
    if mouse.x < m.left || mouse.x >= m.right || mouse.y < m.top || mouse.y >= m.bottom {
        return None;
    }
    let axis = |v: i32, lo: i32, hi: i32| {
        ((v - lo - INSET) as f32 / (hi - lo - 2 * INSET) as f32).clamp(0., 1.)
    };
    Some(Point::at(WORLD_WIDTH * axis(mouse.x, m.left, m.right),
                   WORLD_HEIGHT * axis(mouse.y, m.top, m.bottom)))
}

fn draw_floor(dc: HDC, m: RECT, arena: crate::gameplay::map::Arena) {
    art::frame(dc, m, rgb(150,144,119), rgb(34,38,34));
    use crate::gameplay::map::{CELL, COLS, ROWS};
    for row in 0..ROWS {
        let mut col=0;
        while col<COLS {
            if !arena.floor(col,row) { col+=1; continue; }
            let start=col;
            let color = arena.floor_color(col,row);
            while col<COLS && arena.floor_color(col,row) == color {col+=1;}
            let a=project(m,Point::at(start as f32*CELL,row as f32*CELL));
            let b=project(m,Point::at(col as f32*CELL,(row+1) as f32*CELL));
            fill(dc,&rect(a.x,a.y,b.x-a.x,b.y-a.y),color);
        }
    }

}

thread_local! {
    static FLOOR_IMAGE: std::cell::RefCell<Option<(crate::gameplay::map::Arena, super::render::Surface)>> =
        const { std::cell::RefCell::new(None) };
}

fn draw_camera(dc: HDC, m: RECT, camera: super::scene::Camera) {
    use windows_sys::Win32::Graphics::Gdi::*;
    let [a,b,c,d] = camera.ground_corners().map(|p| project(m, p));
    unsafe {
        let saved = SaveDC(dc);
        if saved == 0 { return; }
        IntersectClipRect(dc, m.left+INSET, m.top+INSET, m.right-INSET+1, m.bottom-INSET+1);
        let pen = CreatePen(PS_SOLID, 3, rgb(255,255,255));
        if pen.is_null() { RestoreDC(dc, saved); return; }
        SelectObject(dc, pen);
        Polyline(dc, [a,b,c,d,a].as_ptr(), 5);
        RestoreDC(dc, saved);
        DeleteObject(pen);
    }
}

pub(super) fn draw(dc: HDC, area: RECT, game: &Game, camera: super::scene::Camera) {
    use windows_sys::Win32::Graphics::Gdi::{BitBlt, SRCCOPY};
    let m = bounds(area);
    let (w,h) = (m.right-m.left, m.bottom-m.top);
    FLOOR_IMAGE.with_borrow_mut(|cache| {
        if !cache.as_ref().is_some_and(|(arena,image)| *arena == game.arena && image.size == (w,h)) {
            *cache = super::render::Surface::new(dc,w,h).map(|image| {
                draw_floor(image.dc,rect(0,0,w,h),game.arena);
                (game.arena,image)
            });
        }
        if let Some((_,image)) = cache {
            unsafe { BitBlt(dc,m.left,m.top,w,h,image.dc,0,0,SRCCOPY); }
        } else {
            draw_floor(dc,m,game.arena);
        }
    });
    draw_camera(dc, m, camera);
    // Draw actors above the objectives.
    for layer in 0..2 {
        for (i, unit) in game.units.iter().enumerate() {
            if !unit.alive() || (!matches!(unit.kind, Kind::Nexus) && !game.visible_unit(unit)) { continue; }
            let order = usize::from(!unit.kind.structure());
            if order != layer { continue; }
            let POINT { x, y } = project(m, unit.position);
            let color = super::scene::team(unit.side);
            match unit.kind {
                Kind::Nexus => {
                    fill(dc, &rect(x-7, y-3, 15, 7), color);
                    fill(dc, &rect(x-3, y-7, 7, 15), color);
                }
                _ => {
                    for dy in -5_i32..=5 {
                        let half = 5 - dy.abs();
                        fill(dc, &rect(x-half, y+dy, half*2+1, 1), color);
                    }
                    if i == PLAYER { fill(dc, &rect(x-1, y-1, 3, 3), rgb(255,255,255)); }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimap_click_maps_back_to_lane_and_stays_clear_of_skills() {
        for width in [645, 1160, 1920] {
            let area = rect(0, 0, width, 780);
            let m = bounds(area);
            assert_eq!(m.right-m.left, (width / 5).clamp(130, 224) * 3 / 2);
            for (_, _, _, icon) in super::super::hud_slots(area, crate::characters::roster::Hero::One) {
                assert!(icon.right < m.left || m.bottom < icon.top);
            }
            for p in [Point::at(0., 0.), Point::at(WORLD_WIDTH * 0.6, WORLD_HEIGHT * 0.3), Point::at(WORLD_WIDTH, WORLD_HEIGHT)] {
                let actual = world_at(area, project(m, p)).unwrap();
                assert!((actual.x-p.x).abs() <= WORLD_WIDTH / (m.right-m.left-2*INSET) as f32);
                assert!((actual.y-p.y).abs() <= WORLD_HEIGHT / (m.bottom-m.top-2*INSET) as f32);
            }
            assert!(world_at(area, POINT { x: m.left-1, y: m.top }).is_none());
        }
    }
}
