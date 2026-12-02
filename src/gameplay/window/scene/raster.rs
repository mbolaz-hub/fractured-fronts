//! Orthographic triangle rasterizer. The depth buffer is shared by the terrain, units and spells.
use super::{Camera, Point};
use crate::gameplay::map::Arena;
use std::cell::RefCell;
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub(super) fn at(p: Point, z: f32) -> Self {
        Self::new(p.x, p.y, z)
    }
    pub fn add(self, b: Self) -> Self {
        Self::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
    fn minus(self, b: Self) -> Self {
        Self::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
    fn times(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
    fn cross(self, b: Self) -> Self {
        Self::new(
            self.y * b.z - self.z * b.y,
            self.z * b.x - self.x * b.z,
            self.x * b.y - self.y * b.x,
        )
    }
    fn normalized(self) -> Self {
        self.times(
            (self.x * self.x + self.y * self.y + self.z * self.z)
                .sqrt()
                .max(0.001)
                .recip(),
        )
    }
}
pub(super) fn shade(color: u32, k: f32) -> u32 {
    let channel =
        |shift: u32| ((((color >> shift) & 255) as f32 * k).clamp(0., 255.) as u32) << shift;
    channel(0) | channel(8) | channel(16)
}
#[derive(Default)]
pub(super) struct Mesh {
    fog: [FogBand; 2],
    pixels: Vec<u32>,
    depth: Vec<f32>,
    width: usize,
    height: usize,
    camera: Option<Camera>,
    ratio: f32,
    pub(super) translucent: bool,
    terrain: Option<std::sync::Arc<TerrainPatch>>,
    pending: Option<std::thread::JoinHandle<TerrainPatch>>,
    // Dynamic geometry uses the terrain reference for both pixel alignment and depth.
    crop: (usize, usize),
}

struct TerrainPatch {
    arena: Arena,
    camera: Camera,
    view_size: (usize, usize),
    ratio: f32,
    stride: usize,
    pixels: Vec<u32>,
    depth: Vec<f32>,
}

impl TerrainPatch {
    const PAD: i32 = 192;

    fn build(arena: Arena, mut camera: Camera, ratio: f32, w: usize, h: usize) -> Self {
        let pad = Self::PAD;
        camera.area.left -= pad;
        camera.area.right += pad;
        camera.area.top -= pad;
        camera.area.bottom += pad;
        let stride = ((camera.area.right - camera.area.left) as f32 * ratio).ceil() as usize;
        let rows = ((camera.area.bottom - camera.area.top) as f32 * ratio).ceil() as usize;
        Self::paint_patch(arena, camera, ratio, w, h, stride, rows, None)
    }

    fn shifted(&self, arena: Arena, mut camera: Camera, ratio: f32, w: usize, h: usize) -> Self {
        if self.arena != arena || self.view_size != (w,h) || self.ratio != ratio
            || self.camera.scale != camera.scale || self.camera.top != camera.top
            || self.camera.area.right-self.camera.area.left != camera.area.right-camera.area.left+2*Self::PAD
            || self.camera.area.bottom-self.camera.area.top != camera.area.bottom-camera.area.top+2*Self::PAD {
            return Self::build(arena,camera,ratio,w,h);
        }
        let r = self.camera.area;
        let (cx,cy,_) = self.camera.project(Vec3::at(camera.center,0.));
        let dx = ((cx - (r.left+r.right) as f32*0.5)*ratio).round() as i32;
        let dy = ((cy - (r.top+r.bottom) as f32*0.5)*ratio).round() as i32;
        let rows = self.depth.len()/self.stride;
        if dx.unsigned_abs() as usize >= self.stride || dy.unsigned_abs() as usize >= rows {
            return Self::build(arena,camera,ratio,w,h);
        }
        // Align the next patch to the same subpixel grid as the cached pixels.
        camera.center = self.camera.center + self.camera.offset(dx as f32/ratio,dy as f32/ratio);
        camera.area = r;
        Self::paint_patch(arena,camera,ratio,w,h,self.stride,rows,Some((self,dx,dy)))
    }

    fn paint_patch(arena: Arena, camera: Camera, ratio: f32, w: usize, h: usize,
        stride: usize, rows: usize, previous: Option<(&Self,i32,i32)>) -> Self {
        let mut next = Self { arena, camera, view_size:(w,h), ratio, stride,
            pixels:vec![0;stride*rows], depth:vec![0.;stride*rows] };
        if let Some((old, dx, dy)) = previous {
            let left = (-dx).max(0) as usize;
            let top = (-dy).max(0) as usize;
            let right = stride - dx.max(0) as usize;
            let bottom = rows - dy.max(0) as usize;
            let (_,_,depth_shift) = old.camera.project(Vec3::at(camera.center,0.));
            for y in top..bottom {
                let dst = y*stride+left;
                let src = (y as i32+dy) as usize*stride+(left as i32+dx) as usize;
                let n = right-left;
                next.pixels[dst..dst+n].copy_from_slice(&old.pixels[src..src+n]);
                for (out,z) in next.depth[dst..dst+n].iter_mut().zip(&old.depth[src..src+n]) {
                    *out = z-depth_shift;
                }
            }
            next.paint_region(0,0,stride,top);
            next.paint_region(0,bottom,stride,rows);
            next.paint_region(0,top,left,bottom);
            next.paint_region(right,top,stride,bottom);
        } else {
            next.paint_region(0,0,stride,rows);
        }
        next
    }

    fn paint_region(&mut self, left:usize, top:usize, right:usize, bottom:usize) {
        if left == right || top == bottom { return; }
        let hi = 2*(right-left);
        let height = 2*(bottom-top);
        let mut terrain = Mesh {
            camera: Some(self.camera), ratio: self.ratio*2., width:hi, height,
            crop:(left*2,top*2), pixels:vec![0x222239;hi*height],
            depth:vec![f32::NEG_INFINITY;hi*height], ..Mesh::default()
        };
        super::landscape::terrain(&mut terrain,self.camera,self.arena);
        let (ox,oy,_) = self.camera.project(Vec3::new(0.,0.,0.));
        let dx = ((self.camera.area.left as f32-ox)*self.ratio).round() as i32;
        let dy = ((self.camera.area.top as f32-oy)*self.ratio).round() as i32;
        for y in top..bottom {
            let line = ((y as i32 + dy) as u32).wrapping_mul(0x85ebca6b);
            for x in left..right {
                let i = 2*(y-top)*hi + 2*(x-left);
                let color = resolve_color([i,i+1,i+hi,i+hi+1].map(|j| terrain.pixels[j]));
                let dst = y*self.stride+x;
                self.depth[dst] = terrain.depth[i+hi+1];
                let key = ((x as i32 + dx) as u32).wrapping_mul(0x9e3779b1) ^ line;
                let grit = (key ^ (key >> 17)).wrapping_mul(0x27d4eb2d) >> 28;
                let delta = grit as i32 - 8;
                let c = |shift:u32| ((((color >> shift) & 255) as i32 + delta).clamp(0,255) as u32) << shift;
                self.pixels[dst] = c(0)|c(8)|c(16);
            }
        }
    }

    fn crop_for(&self, camera: Camera, ratio: f32, w: usize, h: usize) -> Option<(usize, usize)> {
        if self.view_size != (w,h) || self.ratio != ratio || self.camera.top != camera.top ||
            self.camera.scale != camera.scale { return None; }
        let (x, y, _) = self.camera.project(Vec3::at(camera.center, 0.));
        let left = ((x - self.camera.area.left as f32 - (camera.area.right-camera.area.left) as f32 * 0.5) * ratio).round() as i32;
        let top = ((y - self.camera.area.top as f32 - (camera.area.bottom-camera.area.top) as f32 * 0.5) * ratio).round() as i32;
        (left >= 0 && top >= 0 && left as usize + w <= self.stride &&
            top as usize + h <= self.pixels.len()/self.stride).then_some((left as usize, top as usize))
    }
}

fn resolve_color(samples: [u32; 4]) -> u32 {
    let rb = samples.iter().map(|c| c & 0xff00ff).sum::<u32>();
    let g = samples.iter().map(|c| c & 0x00ff00).sum::<u32>();
    ((rb >> 2) & 0xff00ff) | ((g >> 2) & 0x00ff00)
}

const FOG_STEP: usize = 6;
// Binomial filter on the visibility grid. Both bands sample the same halo
// so the blur stays continuous across the threaded render split.
const FOG_KERNEL: [u32; 5] = [1, 4, 6, 4, 1];
const FOG_PAD: usize = FOG_KERNEL.len() / 2;

fn soften_fog(raw: &[u32], cols: usize, rows: usize, horizontal: &mut Vec<u32>, output: &mut Vec<u32>) {
    let padded_cols = cols + 2 * FOG_PAD;
    horizontal.clear();
    for row in raw.chunks_exact(padded_cols) {
        horizontal.extend(row.windows(FOG_KERNEL.len()).map(|window|
            window.iter().zip(FOG_KERNEL).map(|(v, w)| v * w).sum::<u32>()));
    }
    output.resize(rows * cols, 0);
    for (i, value) in output.iter_mut().enumerate() {
        let sum: u32 = FOG_KERNEL.iter().enumerate().map(|(k, w)| horizontal[i+k*cols] * w).sum();
        *value = (sum + 128) / 256;
    }
}

fn parallel_terrain(area: usize) -> bool {
    static MULTICORE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    area >= 480_000 && *MULTICORE.get_or_init(|| std::thread::available_parallelism().is_ok_and(|n| n.get() >= 4))
}

struct TerrainView<'a> {
    patch: &'a TerrainPatch,
    left: usize,
    top: usize,
    width: usize,
    ratio: f32,
    camera: Camera,
    game: &'a super::Game,
}

#[derive(PartialEq)]
struct SampleGrid {
    cols: usize,
    rows: usize,
    first_y: usize,
    bounds: [i32; 4],
    scale: f32,
    ratio: f32,
    top_down: bool,
}

#[derive(Default)]
struct FogBand {
    samples: Vec<u32>,
    raw: Vec<u32>,
    horizontal: Vec<u32>,
    ground_offsets: Vec<Point>,
    projection: Option<SampleGrid>,
    observers: Vec<crate::gameplay::map::SightCache>,
}

impl FogBand {
    fn draw(&mut self, view: &TerrainView, first_y: usize, colors: &mut [u32], depths: &mut [f32]) {
        let game = view.game;
        let width = view.width;
        let height = colors.len() / width;
        let cols = width.div_ceil(FOG_STEP) + 1;
        let rows = height.div_ceil(FOG_STEP) + 1;
        self.raw.resize((rows + 2*FOG_PAD) * (cols + 2*FOG_PAD), 0);
        let side = game.units[super::PLAYER].side;
        let mut count = 0;
        for unit in game.units.iter().filter(|u| u.side == side && u.alive() && !u.kind.structure()) {
            if count == self.observers.len() { self.observers.push(Default::default()); }
            self.observers[count].prepare(game.arena, unit.position);
            count += 1;
        }
        // Only the camera center changes while panning. Keep the exact inverse
        // projection of each sample and translate it using the current center.
        let cam = view.camera;
        let area = cam.area;
        let key = SampleGrid {
            cols, rows, first_y, bounds: [area.left, area.top, area.right, area.bottom],
            scale: cam.scale, ratio: view.ratio, top_down: cam.top,
        };
        if self.projection.as_ref() != Some(&key) {
            let relative = Camera { center: Point::default(), ..cam };
            self.ground_offsets.clear();
            for row in 0..rows + 2*FOG_PAD {
                let dy = ((first_y + row * FOG_STEP) as f32 - (FOG_PAD * FOG_STEP) as f32) / view.ratio - (area.bottom-area.top) as f32 * 0.5;
                for col in 0..cols + 2*FOG_PAD {
                    let dx = ((col * FOG_STEP) as f32 - (FOG_PAD * FOG_STEP) as f32) / view.ratio - (area.right-area.left) as f32 * 0.5;
                    self.ground_offsets.push(relative.offset(dx, dy));
                }
            }
            self.projection = Some(key);
        }
        for (light, &offset) in self.raw.iter_mut().zip(&self.ground_offsets) {
            let ground = cam.center + offset;
            let visible = self.observers[..count].iter_mut().any(|obs|
                game.in_sight_range(obs.origin(), ground) && obs.visible(ground));
            *light = if visible { 256 } else { 64 };
        }
        soften_fog(&self.raw, cols, rows, &mut self.horizontal, &mut self.samples);
        for (y, (color_row, depth_row)) in colors.chunks_exact_mut(width).zip(depths.chunks_exact_mut(width)).enumerate() {
            let offset = (view.top + first_y + y) * view.patch.stride + view.left;
            let source = &view.patch.pixels[offset..offset + width];
            depth_row.copy_from_slice(&view.patch.depth[offset..offset + width]);
            let fy = (y % FOG_STEP) as u32;
            let base = y / FOG_STEP * cols;
            for (col, (dest, src)) in color_row.chunks_mut(FOG_STEP).zip(source.chunks(FOG_STEP)).enumerate() {
                let i = base + col;
                let span = FOG_STEP as u32;
                let left = self.samples[i] * (span - fy) + self.samples[i+cols] * fy;
                let right = self.samples[i+1] * (span - fy) + self.samples[i+cols+1] * fy;
                if left == 256 * span && right == left && self.samples[i+cols] == 256 && self.samples[i+cols+1] == 256 {
                    dest.copy_from_slice(src);
                } else if left == 64 * span && right == left && self.samples[i+cols] == 64 && self.samples[i+cols+1] == 64 {
                    for (out, &pixel) in dest.iter_mut().zip(src) { *out = (pixel >> 2) & 0x3f3f3f; }
                } else {
                    for (x, (out, &pixel)) in dest.iter_mut().zip(src).enumerate() {
                        let x = x as u32;
                        let light = (left * (span-x) + right*x + span*span/2) / (span*span);
                        let rb = ((pixel & 0xff00ff) * light >> 8) & 0xff00ff;
                        let g = ((pixel & 0x00ff00) * light >> 8) & 0x00ff00;
                        *out = rb | g;
                    }
                }
            }
        }
    }
}

thread_local! { static FRAME:RefCell<Mesh> = RefCell::new(Mesh::default()); }
pub(super) fn render(dc: HDC, camera: Camera, game: &super::Game, submit: impl FnOnce(&mut Mesh)) {
    FRAME.with_borrow_mut(|m| {
        let area = camera.area;
        let w = (area.right - area.left).max(1);
        let h = (area.bottom - area.top).max(1);
        let ratio = (1420. / w as f32).min(900. / h as f32).min(1.);
        m.ratio = ratio;
        m.width = (w as f32 * ratio).round().max(1.) as usize;
        m.height = (h as f32 * ratio).round().max(1.) as usize;
        let (width, height) = (m.width, m.height);
        let arena = game.arena;
        let crop = |patch: &TerrainPatch| if patch.arena == arena { patch.crop_for(camera, ratio, width, height) } else { None };
        if m.pending.as_ref().is_some_and(|job| job.is_finished()) {
            if let Ok(next) = m.pending.take().unwrap().join() {
                if crop(&next).is_some() { m.terrain = Some(next.into()); }
            }
        }
        if m.terrain.as_deref().and_then(crop).is_none() {
            let next = match m.terrain.as_deref() {
                Some(old) => old.shifted(arena,camera,ratio,width,height),
                None => TerrainPatch::build(arena,camera,ratio,width,height),
            };
            m.terrain = Some(next.into());
        }
        let patch = m.terrain.as_ref().unwrap();
        let (left, top) = crop(patch).unwrap();
        m.camera = Some(patch.camera);
        m.crop = (left, top);
        let pad = TerrainPatch::PAD as f32 * ratio;
        if m.pending.is_none() && ((left as f32 - pad).abs().max((top as f32 - pad).abs()) > pad * 0.5) {
            let old = patch.clone();
            m.pending = Some(std::thread::spawn(move || old.shifted(arena,camera,ratio,width,height)));
        }
        m.pixels.resize(width * height, 0);
        m.depth.resize(width * height, 0.);
        let surface = TerrainView { patch, left, top, width, ratio, camera, game };
        let split = if parallel_terrain(width * height) { (height / 2 / FOG_STEP) * FOG_STEP } else { 0 };
        let (first_depth, second_depth) = m.depth.split_at_mut(split * width);
        let (first_color, second_color) = m.pixels.split_at_mut(split * width);
        let [first, second] = &mut m.fog;
        if split == 0 {
            first.draw(&surface, 0, second_color, second_depth);
        } else {
            let done = std::thread::scope(|scope| {
                // Disjoint output slices; each half owns its visibility cache.
                let job = std::thread::Builder::new().spawn_scoped(scope, || {
                    first.draw(&surface, 0, first_color, first_depth);
                });
                second.draw(&surface, split, second_color, second_depth);
                match job {
                    Ok(worker) => { worker.join().expect("terrain worker"); true }
                    Err(_) => false,
                }
            });
            if !done { first.draw(&surface, 0, first_color, first_depth); }
        }
        submit(m);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = m.width as i32;
        info.bmiHeader.biHeight = -(m.height as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        unsafe {
            StretchDIBits(
                dc,
                area.left,
                area.top,
                w,
                h,
                0,
                0,
                m.width as i32,
                m.height as i32,
                m.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    })
}
impl Mesh {
    pub(super) fn overhead(&self) -> bool {
        self.camera.unwrap().top
    }

    pub(super) fn draw_sprite(&mut self, origin: Vec3, frame: super::models::Sprite<'_>) {
        let anchor = self.screen(origin);
        // The atlas stores two samples per world unit, plus orthographic depth.
        let scale = self.camera.unwrap().scale * self.ratio * 0.5;
        let left = anchor.x + f32::from(frame.left) * scale;
        let top = anchor.y + f32::from(frame.top) * scale;
        let bound = |v: f32, limit: usize| (v - 0.5).ceil().clamp(0., limit as f32) as usize;
        let x0 = bound(left, self.width);
        let x1 = bound(left + frame.width as f32 * scale, self.width);
        let y0 = bound(top, self.height);
        let y1 = bound(top + frame.height as f32 * scale, self.height);
        let inv = scale.recip();
        for y in y0..y1 {
            let sy = (((y as f32 + 0.5 - top) * inv) as usize).min(frame.height-1);
            let row = &frame.pixels[sy*frame.width*4..(sy+1)*frame.width*4];
            for x in x0..x1 {
                let sx = (((x as f32 + 0.5 - left) * inv) as usize).min(frame.width-1) * 4;
                let depth = row[sx+3];
                if depth == 0 { continue; }
                let dst = y*self.width+x;
                let z = anchor.z + (f32::from(depth)-81.)*0.5;
                if z >= self.depth[dst] {
                    self.depth[dst] = z;
                    self.pixels[dst] = u32::from_le_bytes([row[sx],row[sx+1],row[sx+2],0]);
                }
            }
        }
    }

    pub(super) fn screen(&self, v: Vec3) -> Vec3 {
        let c = self.camera.unwrap();
        let (x, y, depth) = c.project(v);
        Vec3::new(
            (x - c.area.left as f32) * self.ratio - self.crop.0 as f32,
            (y - c.area.top as f32) * self.ratio - self.crop.1 as f32,
            depth,
        )
    }
    pub fn face(&mut self, points: &[Vec3], color: u32) {
        if points.len() < 3 {
            return;
        }
        let a = self.screen(points[0]);
        let mut b = self.screen(points[1]);
        let dib = ((color & 255) << 16) | (color & 0xff00) | (color >> 16);
        for p in &points[2..] {
            let c = self.screen(*p);
            self.triangle(a, b, c, dib);
            b = c;
        }
    }
    pub(super) fn triangle(&mut self, a: Vec3, b: Vec3, c: Vec3, color: u32) {
        let min_x = a.x.min(b.x).min(c.x);
        let max_x = a.x.max(b.x).max(c.x);
        let min_y = a.y.min(b.y).min(c.y);
        let max_y = a.y.max(b.y).max(c.y);
        // Raster samples are at pixel centers. Leave a margin for the barycentric
        // edge tolerance; most small mesh faces have no samples on their outer row.
        let pad_y = (0.001 + (max_y - min_y) * 0.0002).min(0.5);
        let pad_x = (0.001 + (max_x - min_x) * 0.0002).min(0.5);
        let x0 = min_x.max(0.) as usize;
        let y0 = (min_y - 0.5 - pad_y).ceil().max(min_y.floor()).max(0.) as usize;
        let x1 = (max_x + 0.5 + pad_x).min(max_x.ceil()).clamp(0.,self.width as f32) as usize;
        let y1 = (max_y + 0.5 + pad_y).min(max_y.ceil()).clamp(0.,self.height as f32) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (dx1, dy1, dx2, dy2) = (b.x - a.x, b.y - a.y, c.x - a.x, c.y - a.y);
        let area = dx1 * dy2 - dx2 * dy1;
        if area.abs() < 0.012 {
            return;
        }
        let inv = 1. / area;
        let du = dy2 * inv;
        let dv = -dy1 * inv;
        let x = x0 as f32 + 0.5 - a.x;
        for y in y0..y1 {
            let sy = y as f32 + 0.5 - a.y;
            let mut u = (x * dy2 - sy * dx2) * inv;
            let mut v = (sy * dx1 - x * dy1) * inv;
            let row = y * self.width;
            let colors = &mut self.pixels[row+x0..row+x1];
            let depths = &mut self.depth[row+x0..row+x1];
            for (pixel, depth) in colors.iter_mut().zip(depths) {
                if u >= -0.00005 && v >= -0.00005 && u + v <= 1.00005 {
                    let z = a.z + u * (b.z - a.z) + v * (c.z - a.z);
                    if z >= *depth {
                        *depth = z;
                        *pixel = if self.translucent {
                            // Average RGB channels separately so lights retain the underlying silhouette.
                            let background = *pixel;
                            (background & color) + (((background ^ color) & 0xfefefe) >> 1)
                        } else { color }
                    }
                }
                u += du;
                v += dv;
            }
        }
    }
    pub fn segment(&mut self, a: Vec3, b: Vec3, r: f32, color: u32) {
        let dir = b.minus(a).normalized();
        let across = dir
            .cross(if dir.z.abs() < 0.9 {
                Vec3::new(0., 0., 1.)
            } else {
                Vec3::new(0., 1., 0.)
            })
            .normalized()
            .times(r);
        let up = dir.cross(across);
        let offsets = [across, up, across.times(-1.), up.times(-1.)];
        for i in 0..4 {
            let v = offsets[i];
            let w = offsets[(i + 1) % 4];
            self.face(
                &[a.add(v), b.add(v), b.add(w), a.add(w)],
                shade(color, [1.05, 0.86, 0.65, 0.90][i]),
            );
        }
        self.face(&offsets.map(|p| b.add(p)), color);
        self.face(&offsets.map(|p| a.add(p)), color);
    }
    pub fn gem(&mut self, c: Vec3, r: f32, height: f32, color: u32) {
        let top = c.add(Vec3::new(0., 0., height / 2.));
        let low = c.add(Vec3::new(0., 0., -height / 2.));
        let rim = |i: usize| {
            let t = i as f32 * std::f32::consts::TAU / 6.;
            c.add(Vec3::new(r * t.cos(), r * t.sin(), 0.))
        };
        for i in 0..6 {
            let (a, b) = (rim(i), rim(i + 1));
            let k = 0.85 + 0.22 * (i as f32).cos();
            self.face(&[top, a, b], shade(color, k + 0.14));
            self.face(&[low, a, b], shade(color, k - 0.15));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_wall_coverage_blends_each_color_channel() {
        assert_eq!(resolve_color([0xff0000, 0x00ff00, 0x0000ff, 0xffffff]), 0x7f7f7f);
    }

    #[test]
    fn fog_edge_fades_gradually_between_unchanged_interiors() {
        let cols = 17;
        let row: Vec<_> = (0..cols + 2*FOG_PAD).map(|x| if x < 11 { 64 } else { 256 }).collect();
        let mut result = Vec::new();
        soften_fog(&row.repeat(1 + 2*FOG_PAD), cols, 1, &mut Vec::new(), &mut result);
        assert_eq!((result[0], result[cols-1]), (64, 256));
        assert!(result.windows(2).all(|v| v[0] <= v[1]));
        assert!(result.iter().filter(|&&v| v > 64 && v < 256).count() >= FOG_KERNEL.len()-1);
    }

    #[test]
    fn both_floor_images_render_at_their_world_coordinates() {
        use super::super::rect;
        use crate::gameplay::map::{CELL, COLS, ROWS};
        for arena in [Arena::West, Arena::East] {
            // Sample an interior slab away from the authored seam and landmarks.
            let (x,y) = (1..ROWS-1).flat_map(|y| (1..COLS-1).map(move |x| (x,y)))
                .find(|&(x,y)| arena.floor(x,y) && arena.floor(x+1,y) && arena.floor(x,y+1)).unwrap();
            let center = Point::at((x as f32 + 0.5)*CELL,(y as f32 + 0.5)*CELL);
            let camera = Camera::at(rect(0,0,128,128),center,true);
            let mut mesh = Mesh { camera: Some(camera), ratio: 1., width: 128, height: 128,
                pixels: vec![0;128*128], depth: vec![f32::NEG_INFINITY;128*128], ..Mesh::default() };
            super::super::landscape::terrain(&mut mesh,camera,arena);
            let color = arena.floor_color(x,y);
            assert_eq!(mesh.pixels[64*128+64], (color >> 16) | (color & 0xff00) | ((color & 255)<<16));
        }
    }

    #[test]
    fn scrolled_terrain_matches_a_fresh_render_in_both_views() {
        use crate::gameplay::map::Arena;
        use super::super::rect;
        for top in [false, true] {
            let mut cam = Camera::at(rect(0,0,340,220),Point::at(1250.,1750.),top);
            let mut patch = TerrainPatch::build(Arena::West,cam,1.,340,220);
            for (dx,dy) in [(73.,42.),(-101.,-68.)] {
                cam.center = cam.center + cam.offset(dx,dy);
                patch = patch.shifted(Arena::West,cam,1.,340,220);
                let reference = TerrainPatch::build(Arena::West,cam,1.,340,220);
                // Subpixel rounding can affect a sample exactly on a face edge.
                let different = patch.pixels.iter().zip(&reference.pixels)
                    .filter(|(a,b)| a != b).count();
                assert!(different < patch.pixels.len()/100, "{different} differing pixels");
                // Large floor triangles accumulate small scanline interpolation errors.
                let bad_depth = patch.depth.iter().zip(&reference.depth)
                    .filter(|(a,b)| (*a-*b).abs() > 0.25).count();
                assert!(bad_depth < patch.depth.len()/100, "{bad_depth} differing depths");
            }
        }
    }

    #[test]
    fn splitting_the_terrain_preserves_fog_and_depth_at_odd_resolutions() {
        use crate::characters::roster::Hero;
        use super::super::{Game, PLAYER, rect};
        let mut game = Game::with_hero(Hero::One);
        let mut full = FogBand::default();
        let mut halves = [FogBand::default(), FogBand::default()];
        for (width, height, top_down, ratio) in [(365, 211, false, 1.), (499, 325, true, 0.75)] {
            let mut camera = Camera::at(rect(0,0,width,height), game.units[PLAYER].position, top_down);
            game.top_down = top_down;
            game.view_scale = camera.scale;
            let (w,h) = ((width as f32*ratio).round() as usize, (height as f32*ratio).round() as usize);
            let patch = TerrainPatch::build(game.arena,camera,ratio,w,h);
            for pan in [0., 34.] {
                camera.center.x += pan;
                let (left,top) = patch.crop_for(camera,ratio,w,h).unwrap();
                let view = TerrainView { patch: &patch, left, top, width:w, ratio, camera, game:&game };
                let mut reference = vec![0;w*h];
                let mut depth = vec![0.;w*h];
                full.draw(&view,0,&mut reference,&mut depth);
                let mut colors = vec![0;w*h];
                let mut split_depth = vec![0.;w*h];
                let split = (h/2/FOG_STEP)*FOG_STEP;
                let (upper,lower) = colors.split_at_mut(split*w);
                let (du,dl) = split_depth.split_at_mut(split*w);
                halves[0].draw(&view,0,upper,du);
                halves[1].draw(&view,split,lower,dl);
                assert_eq!(reference,colors);
                assert_eq!(depth,split_depth);
            }
        }
    }

    #[test]
    fn baked_character_pixels_respect_depth_and_transparency() {
        use super::super::{models::Sprite, rect};
        let mut camera = Camera::at(rect(0,0,4,4),Point::default(),true);
        camera.scale = 2.;
        let mut mesh = Mesh { camera:Some(camera),ratio:1.,width:4,height:4,
            pixels:vec![0;16],depth:vec![0.;16],..Mesh::default() };
        mesh.depth[5] = 20.;
        let data = [255,0,0,101, 255,0,0,101, 255,0,0,0];
        let frame = Sprite { left:-1,top:-1,width:3,height:1,pixels:&data };
        mesh.draw_sprite(Vec3::default(),frame);
        assert_eq!(&mesh.pixels[5..8], &[0,255,0]);
        assert_eq!(&mesh.depth[5..8], &[20.,10.,0.]);
    }

    #[test]
    fn foreground_triangle_occludes_background_in_both_draw_orders() {
        let mut m = Mesh {
            width: 16,
            height: 16,
            pixels: vec![0; 256],
            depth: vec![f32::NEG_INFINITY; 256],
            ..Mesh::default()
        };
        for (z, color) in [(8., 11), (2., 22), (12., 33)] {
            m.triangle(
                Vec3::new(2., 2., z),
                Vec3::new(13., 2., z),
                Vec3::new(6., 13., z),
                color,
            );
            assert_eq!(m.pixels[6 * 16 + 6], if z <= 8. { 11 } else { 33 });
        }
    }
}
