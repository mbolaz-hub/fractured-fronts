use super::{hud_slots, MatchWindow, START, board, button_hero, rect, viewport};
use crate::{
    gameplay::simulation::{Game, PLAYER},
    ui::{
        art,
        controls::fill,
        theme::{ACCENT, BACKGROUND, BORDER, HEADER, TEXT, rgb},
    },
};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, RECT},
    Graphics::Gdi::*,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS},
        WindowsAndMessaging::*,
    },
};

fn label(dc: HDC, font: HFONT, value: &str, mut area: RECT, color: COLORREF, flags: u32) {
    let words: Vec<u16> = value.encode_utf16().collect();
    text(dc, font, &words, &mut area, color, flags);
}

fn text(dc: HDC, font: HFONT, words: &[u16], area: &mut RECT, color: COLORREF, flags: u32) {
    if words.is_empty() {
        return;
    }
    unsafe {
        let previous_font = if font.is_null() {
            null_mut()
        } else {
            SelectObject(dc, font)
        };
        let previous_color = SetTextColor(dc, color);
        let previous_mode = SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(
            dc,
            words.as_ptr(),
            words.len() as i32,
            area,
            flags | DT_NOPREFIX,
        );
        SetBkMode(dc, previous_mode);
        SetTextColor(dc, previous_color);
        if !previous_font.is_null() {
            SelectObject(dc, previous_font);
        }
    }
}

pub(super) fn paint_button(state: &MatchWindow, item: &DRAWITEMSTRUCT) {
    let id = item.CtlID as u16;
    let hero = button_hero(id);
    let selected = hero == Some(state.hero.get()) || matches!((id,state.arena.get()),
        (super::WEST,super::Arena::West) | (super::EAST,super::Arena::East));
    let highlighted = selected || id == START;
    let focused = item.itemState & ODS_FOCUS != 0;
    let edge = if focused || highlighted {
        ACCENT
    } else {
        BORDER
    };
    fill(item.hDC, &item.rcItem, edge);
    let mut inner = item.rcItem;
    let padding = if focused { 2 } else { 1 };
    unsafe { InflateRect(&mut inner, -padding, -padding) };
    fill(
        item.hDC,
        &inner,
        if highlighted {
            rgb(71, 37, 112)
        } else {
            HEADER
        },
    );

    if let Some(hero) = hero {
        unsafe { InflateRect(&mut inner, -3, -3) };
        art::hero_portrait(item.hDC, inner, hero, true);
        return;
    }
    let mut title = [0; 128];
    let length = unsafe { GetWindowTextW(item.hwndItem, title.as_mut_ptr(), 128) }.max(0) as usize;
    text(
        item.hDC,
        state.normal,
        &title[..length],
        &mut inner,
        if highlighted { ACCENT } else { TEXT },
        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
    );
}

fn draw_selection(dc: HDC, state: &MatchWindow, area: RECT) {
    let width = area.right;
    for (column, hero) in crate::characters::roster::Hero::ALL.into_iter().enumerate() {
        let icon=super::icon_rect(column);
        label(dc,state.normal,hero.name(),rect(icon.left-5,icon.bottom+3,70,24),TEXT,
              DT_SINGLELINE | DT_CENTER);
    }
    fill(dc, &rect(0, 0, width, 88), HEADER);
    fill(dc, &rect(0, 87, width, 1), BORDER);
    label(
        dc,
        state.heading,
        "Wybierz postać i mapę",
        rect(22, 13, width - 310, 43),
        TEXT,
        DT_SINGLELINE,
    );
}

fn draw_death_screen(dc: HDC, state: &MatchWindow, area: RECT, game: &Game) {
    let center_x = (area.left + area.right) / 2;
    let center_y = (area.top + area.bottom) / 2;
    let centered = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
    art::frame(dc, rect(center_x-110, center_y-58, 220, 96), BORDER, BACKGROUND);
    label(dc, state.normal, "Odrodzenie za", rect(center_x-110, center_y-50, 220, 26), TEXT, centered);
    let seconds = game.units[PLAYER].respawn.ceil() as u32;
    label(dc, state.heading, &format!("{seconds} s"), rect(center_x-110, center_y-22, 220, 44), ACCENT, centered);

    let sources = game.units.iter().enumerate().zip(game.damage_received).filter(|(_, amount)| *amount > 0.);
    let left = area.right - 280;
    let top = area.top + 16;
    art::frame(dc, rect(left, top, 264, 44 + sources.clone().count() as i32 * 28), BORDER, BACKGROUND);
    label(dc, state.normal, "Otrzymane obrażenia", rect(left+12, top+6, 240, 26), ACCENT, DT_VCENTER | DT_SINGLELINE);
    for (row, ((actor, unit), amount)) in sources.enumerate() {
        let name = unit.kind.hero().map_or_else(|| "Nexus".to_owned(), |hero| format!("Bot {actor} - {}", hero.name()));
        let y = top + 36 + row as i32 * 28;
        label(dc, state.normal, &name, rect(left+12, y, 154, 26), TEXT, DT_VCENTER | DT_SINGLELINE);
        label(dc, state.normal, &format!("{amount:.1}"), rect(left+168, y, 84, 26), TEXT, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
    }
}

fn draw_arena(dc: HDC, state: &MatchWindow, area: RECT, game: &Game) {
    let arena = board(area);
    let camera = super::scene::Camera::at(arena, state.camera.get(), state.top_down.get());
    super::scene::draw(dc, camera, game, state.show_range.get());
    let width = area.right;
    if game.result == 0 {
        super::minimap::draw(dc, area, game, camera);
        let hero = state.hero.get();
        for (_, slot, column, outer) in hud_slots(area, hero) {
            let seconds = game.units[PLAYER].cooldown(slot).ceil() as u32;
            fill(dc, &outer, if seconds == 0 { ACCENT } else { BORDER });
            let mut icon = outer;
            unsafe { InflateRect(&mut icon, -2, -2) };
            art::ability_icon(dc, icon, hero, column, seconds > 0);
            if seconds > 0 {
                label(dc, state.heading, &seconds.to_string(), icon, rgb(255,255,255),
                      DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
        }
        if !game.units[PLAYER].alive() {
            draw_death_screen(dc, state, area, game);
        }
    } else {
        let center = (arena.top + arena.bottom) / 2;
        let left = (width - 294) / 2;
        art::frame(
            dc,
            rect(
                left,
                center - 33,
                294,
                if game.result != 0 { 109 } else { 68 },
            ),
            ACCENT,
            BACKGROUND,
        );
        let status = match game.result {
            1 => "Zwycięstwo".to_owned(),
            2 => "Porażka".to_owned(),
            3 => "Remis".to_owned(),
            _ => String::new(),
        };
        label(
            dc,
            state.heading,
            &status,
            rect(left, center - 28, 294, 46),
            TEXT,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
}

/// Bitmap selected into a private DC. The owner drops it on resize or window teardown.
pub(super) struct Surface {
    pub(super) dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pub(super) size: (i32,i32),
}

impl Surface {
    pub(super) fn new(screen: HDC, width: i32, height: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(screen);
            if dc.is_null() { return None; }
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            Some(Self { dc, bitmap, previous, size: (width,height) })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub(super) fn draw(window: HWND, state: &MatchWindow) {
    let mut paint = PAINTSTRUCT::default();
    let screen = unsafe { BeginPaint(window, &mut paint) };
    let area = viewport(window);
    if !screen.is_null() && area.right > 0 && area.bottom > 0 {
        let mut cache = state.backbuffer.borrow_mut();
        if cache.as_ref().map(|s| s.size) != Some((area.right,area.bottom)) {
            *cache = Surface::new(screen, area.right, area.bottom);
        }
        let memory = cache.as_ref().map_or(screen, |s| s.dc);
        if let Some(round) = state.round.borrow().as_ref() {
            draw_arena(memory, state, area, &round.game);
        } else {
            fill(memory, &area, BACKGROUND);
            draw_selection(memory, state, area);
        }
        if cache.is_some() {
            unsafe { BitBlt(screen, 0, 0, area.right, area.bottom, memory, 0, 0, SRCCOPY); }
        }
    }
    unsafe { EndPaint(window, &paint) };
}
