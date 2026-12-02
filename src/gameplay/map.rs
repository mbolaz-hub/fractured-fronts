//! Gameplay and rendering share the walkable pixels of the baked Blender floor maps.
use super::geometry::Point;
use std::{cell::RefCell, collections::VecDeque, sync::LazyLock};

pub(super) const COLS: usize = 160;
pub(super) const ROWS: usize = 96;
pub(super) const CELL: f32 = 32.;
pub(super) const PLAN_SCALE: f32 = CELL / 4.;
const COUNT: usize = COLS * ROWS;
// A route stores the next cell toward one goal. Keep frequently used goals for
// both teams, including their patrol destinations, moving targets and bases.
const ROUTE_CACHE_SIZE: usize = 12;
const NO_ROUTE: u16 = u16::MAX;
const _: () = assert!(COUNT <= NO_ROUTE as usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arena { West, East }

const BMP_BYTES: usize = 54 + COUNT * 3;
const FLOOR_IMAGES: [&[u8; BMP_BYTES]; 2] = [
    include_bytes!("../../assets/maps/west.bmp"),
    include_bytes!("../../assets/maps/east.bmp"),
];

static GRIDS: LazyLock<[Vec<bool>; 2]> = LazyLock::new(|| FLOOR_IMAGES.map(|bmp|
    bmp[54..].chunks_exact(3).map(|p| p != [0, 0, 0]).collect()
));

impl Arena {
    pub(super) fn floor_color(self, col: usize, row: usize) -> u32 {
        let offset = 54 + 3 * (row * COLS + col);
        let pixel = &FLOOR_IMAGES[self as usize][offset..offset+3];
        crate::ui::theme::rgb(pixel[2], pixel[1], pixel[0])
    }

    fn grid(self) -> &'static [bool] { &GRIDS[self as usize] }

    pub(super) fn floor(self, x: usize, y: usize) -> bool {
        x < COLS && y < ROWS && self.grid()[y * COLS + x]
    }

    pub(super) fn patrol_point(self) -> Point {
        use std::hash::{BuildHasher, RandomState};
        let rng = RandomState::new();
        for n in 0usize.. {
            let cell = rng.hash_one(n) as usize % COUNT;
            if (COLS/4..3*COLS/4).contains(&(cell % COLS)) && self.grid()[cell] {
                return center(cell);
            }
        }
        unreachable!()
    }

    pub(super) fn bases(self) -> [Point; 2] {
        use std::hash::{BuildHasher, RandomState};
        let rng = RandomState::new();
        [false, true].map(|east| {
            let candidates = (0..COUNT).filter(|&i| {
                let x = i % COLS;
                let y = i / COLS;
                let in_base_zone = if east { x >= 3 * COLS / 4 } else { x < COLS / 4 };
                in_base_zone && x >= 3 && y >= 3 && (x-3..=x+3).all(|col|
                    (y-3..=y+3).all(|row| self.floor(col,row)))
            });
            center(candidates.max_by_key(|&i| rng.hash_one(i)).expect("base site"))
        })
    }
}

// Prefix sums answer "does this entire rectangle contain only floor?" in O(1).
// For corners and other mixed rectangles, retain the precise movement ray test.
static WALL_SUMS: LazyLock<[Vec<u32>; 2]> = LazyLock::new(|| [Arena::West, Arena::East].map(|arena| {
    let stride = COLS + 1;
    let mut sums = vec![0; stride * (ROWS + 1)];
    for y in 0..ROWS {
        let mut walls = 0;
        for x in 0..COLS {
            walls += u32::from(!arena.floor(x, y));
            sums[(y + 1) * stride + x + 1] = sums[y * stride + x + 1] + walls;
        }
    }
    sums
}));

impl Arena {
    pub(super) fn clear_sight(self, from: Point, to: Point) -> bool {
        let a = index(from);
        let b = index(to);
        if !self.grid()[b] {
            return from.distance(to) < 0.001;
        }
        let (ax, ay) = (a % COLS, a / COLS);
        let (bx, by) = (b % COLS, b / COLS);
        let (l,r) = (ax.min(bx), ax.max(bx) + 1);
        let (t,d) = (ay.min(by)*(COLS+1), (ay.max(by)+1)*(COLS+1));
        let sums = &WALL_SUMS[self as usize];
        if sums[d+r] + sums[t+l] == sums[d+l] + sums[t+r] {
            return true;
        }
        // Traverse the actual grid crossings. Fixed-length movement steps can
        // clip a nearby corner even when the sight ray misses it.
        let (mut x, mut y) = (ax, ay);
        let dx = to.x as f64 - from.x as f64;
        let dy = to.y as f64 - from.y as f64;
        let sx = if dx > 0. { 1 } else { -1 };
        let sy = if dy > 0. { 1 } else { -1 };
        while (x, y) != (bx, by) {
            let cross_x = if x == bx { f64::INFINITY } else {
                (((x + usize::from(sx > 0)) as f64 * CELL as f64 - from.x as f64) * dy.abs()).abs()
            };
            let cross_y = if y == by { f64::INFINITY } else {
                (((y + usize::from(sy > 0)) as f64 * CELL as f64 - from.y as f64) * dx.abs()).abs()
            };
            if cross_x == cross_y && (!self.floor(x.wrapping_add_signed(sx), y)
                || !self.floor(x, y.wrapping_add_signed(sy))) { return false; }
            if cross_x <= cross_y { x = x.wrapping_add_signed(sx); }
            if cross_y <= cross_x { y = y.wrapping_add_signed(sy); }
            if !self.floor(x, y) { return false; }
        }
        true
    }
}

// Cache only results shared by every pair of positions in two floor cells.
#[derive(Clone, Copy, PartialEq, Default)]
enum Sight { #[default] Unknown, Clear, Blocked, Trace }

#[derive(Default)]
pub(super) struct SightCache {
    key: Option<(Arena, usize)>,
    origin: Point,
    cells: Vec<Sight>,
}

impl SightCache {
    pub(super) fn prepare(&mut self, arena: Arena, origin: Point) {
        self.origin = origin;
        let key = (arena,index(origin));
        if self.key != Some(key) {
            self.cells.resize(COUNT,Sight::Unknown);
            self.cells.fill(Sight::Unknown);
            self.key = Some(key);
        }
    }

    pub(super) fn origin(&self) -> Point { self.origin }

    pub(super) fn visible(&mut self, point: Point) -> bool {
        let (arena, source) = self.key.expect("prepared observer");
        let target = index(point);
        let entry = &mut self.cells[target];
        if *entry == Sight::Unknown {
            *entry = arena.classify_sight(source,target);
        }
        match *entry {
            Sight::Clear => true,
            Sight::Blocked => {
                let d = self.origin - point;
                d.x * d.x + d.y * d.y < 0.001 * 0.001
            }
            _ => arena.clear_sight(self.origin,point),
        }
    }
}

impl Arena {
    fn classify_sight(self, source: usize, target: usize) -> Sight {
        if !self.grid()[source] { return Sight::Trace; }
        if !self.grid()[target] { return Sight::Blocked; }
        let x = (source%COLS) as f32 + 0.5;
        let y = (source/COLS) as f32 + 0.5;
        let dx = (target%COLS) as f32 + 0.5 - x;
        let dy = (target/COLS) as f32 + 0.5 - y;
        let steps = dx.abs().max(dy.abs()) as usize;
        if steps == 0 { return Sight::Clear; }

        let sums = &WALL_SUMS[self as usize];
        let mut clear = true;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let (cx,cy) = (x+t*dx,y+t*dy);
            let walls = |half: f32| {
                let l = ((cx-half) as usize).min(COLS-1);
                let r = ((cx+half) as usize + 1).min(COLS);
                let top = ((cy-half) as usize).min(ROWS-1);
                let bottom = ((cy+half) as usize + 1).min(ROWS);
                let (a,b) = (top*(COLS+1),bottom*(COLS+1));
                (sums[b+r]+sums[a+l]-sums[b+l]-sums[a+r], ((r-l)*(bottom-top)) as u32)
            };
            // Any endpoints in these cells shift the interpolated point by at most
            // half a cell. clear_segment samples every 0.24 cells or less.
            let (blocked,area) = walls(0.75);
            if blocked == area { return Sight::Blocked; }
            // Consecutive centers are at most a cell apart. This wider envelope
            // covers the whole ray, including both sides of a diagonal crossing.
            if clear && walls(1.25).0 != 0 { clear = false; }
        }
        if clear { Sight::Clear } else { Sight::Trace }
    }
}

fn index(p: Point) -> usize {
    (p.y / CELL).clamp(0., (ROWS-1) as f32) as usize * COLS
        + (p.x / CELL).clamp(0., (COLS-1) as f32) as usize
}
fn center(i: usize) -> Point {
    Point::at(((i%COLS) as f32+0.5)*CELL, ((i/COLS) as f32+0.5)*CELL)
}
impl Arena {
pub(super) fn on_floor(self, p: Point) -> Point {
    if self.grid()[index(p)] { return p; }
    let nearest = (0..COUNT).filter(|&i| self.grid()[i]).min_by_key(|&i| {
        let d = center(i)-p;
        (d.x*d.x+d.y*d.y) as u64
    }).unwrap();
    center(nearest)
}
fn routes(self, goal: usize, next: &mut Vec<u16>) {
    let grid = self.grid();
    next.clear();
    next.resize(COUNT, NO_ROUTE);
    let mut queue = VecDeque::from([goal]);
    next[goal] = goal as u16;
    while let Some(i) = queue.pop_front() {
        for j in [i.wrapping_sub(1), i+1, i.wrapping_sub(COLS), i+COLS] {
            if j < COUNT && grid[j] && next[j] == NO_ROUTE && (j%COLS).abs_diff(i%COLS) <= 1 {
                next[j] = i as u16;
                queue.push_back(j);
            }
        }
    }
}
// Test the crossed cells in sub-cell steps, including both sides at a diagonal corner.
pub(super) fn clear_segment(self, from: Point, to: Point) -> Point {
    let delta = to-from;
    let steps = (delta.length()/(CELL*0.24)).ceil().max(1.) as usize;
    let grid = self.grid();
    let mut last = from;
    for k in 1..=steps {
        let p=from+delta*(k as f32/steps as f32);
        if !grid[index(p)] || !grid[index(Point::at(last.x,p.y))] || !grid[index(Point::at(p.x,last.y))] { break; }
        last=p;
    }
    last
}
pub(super) fn waypoint(self, from: Point, to: Point) -> Point {
    if from.distance(to)<0.01 { return from; }
    let to=self.on_floor(to);
    if self.clear_segment(from,to).distance(to)<0.01 { return to; }
    let goal=index(to);
    ROUTES.with_borrow_mut(|cache| {
        match cache.iter().position(|entry| entry.arena == self && entry.goal == goal) {
            Some(0) => {}
            Some(i) => {
                let entry = cache.remove(i).unwrap();
                cache.push_front(entry);
            }
            None => {
                let mut next = if cache.len() == ROUTE_CACHE_SIZE {
                    cache.pop_back().unwrap().next
                } else {
                    Vec::new()
                };
                self.routes(goal, &mut next);
                cache.push_front(Route { arena: self, goal, next });
            }
        }
        let next = &cache[0].next;
        let mut cell=index(from);
        let mut target=from;
        for _ in 0..12 {
            let j = next[cell] as usize;
            if j == NO_ROUTE as usize || j == cell {break;}
            let point=center(j);
            if self.clear_segment(from,point).distance(point)>0.01 {break;}
            target=point;
            cell=j;
        }
        target
    })
}
}

struct Route {
    arena: Arena,
    goal: usize,
    next: Vec<u16>,
}

thread_local! { static ROUTES: RefCell<VecDeque<Route>> = RefCell::default(); }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fog_cache_matches_ray_tests_as_observers_cross_cells_and_switch_arenas() {
        let mut cache = SightCache::default();
        let mut seed = 3u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };
        for arena in [Arena::West, Arena::East] {
            for _ in 0..256 {
                let cell = index(arena.on_floor(center((random()*COUNT as f32) as usize)));
                for shift in [-0.499, 0., 0.499] {
                    let origin = center(cell) + Point::at(shift,-shift)*CELL;
                    cache.prepare(arena,origin);
                    for _ in 0..128 {
                        let target = origin + Point::at(random()-0.5,random()-0.5)*(48.*CELL);
                        let exact = arena.clear_sight(origin,target);
                        assert_eq!(cache.visible(target),exact);
                    }
                }
            }
        }
    }

    #[test]
    fn five_bot_destinations_remain_cached_together() {
        let arena = Arena::West;
        let start = Point::at(157.*PLAN_SCALE,221.*PLAN_SCALE);
        let goals: Vec<_> = (0..COUNT).filter(|&i| arena.grid()[i] && i%COLS >= COLS/2)
            .map(center).filter(|&p| !arena.clear_sight(start,p)).take(5).collect();
        assert_eq!(goals.len(),5);
        for _ in 0..2 {
            for &goal in &goals { arena.waypoint(start,goal); }
            ROUTES.with_borrow(|cache| {
                assert!(goals.iter().all(|&p| cache.iter().any(|r| r.arena == arena && r.goal == index(p))));
            });
        }
    }

    #[test]
    fn mirrored_rooms_and_bases_connect() {
        for arena in [Arena::West, Arena::East] {
            let [blue,red] = arena.bases();
            let width = COLS as f32 * CELL;
            assert!(blue.x < width/4. && red.x > width*0.75);
            let mut paths = Vec::new();
            arena.routes(index(blue), &mut paths);
            for i in 0..COUNT {
                let x = i % COLS;
                let y = i / COLS;
                assert_eq!(arena.floor(x,y), arena.floor(COLS-1-x,y));
                assert!(!arena.floor(x,y) || paths[i] != NO_ROUTE);
            }
            let mut p = blue;
            for _ in 0..6000 {
                if p.distance(red) < 1. { break; }
                let d = arena.waypoint(p,red)-p;
                p = p+d.direction()*d.length().min(5.);
                assert!(arena.grid()[index(p)]);
            }
            assert!(p.distance(red)<1.);
        }
    }
}
