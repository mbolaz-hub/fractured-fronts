use super::map::Arena;
mod abilities;
mod effects;

use super::geometry::Point;
#[cfg(test)]
use super::geometry::{LANE_CENTER, WORLD_WIDTH};
use crate::characters::roster::Hero;
use crate::characters::Stats;
use abilities::{SkillHit, Zone};
pub(crate) use effects::{Effect, Shape, Tone};
use effects::{Status, Trace};

const MATCH_LENGTH: f32 = 20. * 60.;

pub(super) const SIGHT_RADIUS_PX: f32 = 1200.;
pub(crate) const PLAYER: usize = 0;
#[cfg(test)]
const BOT: usize = 1;
const HERO_COUNT: usize = 6;
const BLUE_NEXUS: usize = HERO_COUNT;
const RED_NEXUS: usize = BLUE_NEXUS + 1;
const UNIT_COUNT: usize = RED_NEXUS + 1;
pub(crate) const RESULT_DRAW: u32 = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Blue,
    Red,
}

impl Side {
    pub(crate) fn nexus(self) -> usize {
        if self == Self::Blue {
            BLUE_NEXUS
        } else {
            RED_NEXUS
        }
    }

    fn enemy(self) -> Self {
        if self == Self::Blue {
            Self::Red
        } else {
            Self::Blue
        }
    }

    pub(crate) fn faction(self) -> &'static str {
        if self == Self::Blue {
            "Księżycowa"
        } else {
            "Słoneczna"
        }
    }

    fn advance(self) -> f32 {
        if self == Self::Blue { 1. } else { -1. }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Hero(Hero),
    Nexus,
}

#[derive(Clone, Copy)]
enum Damage {
    Physical(f32),

}



impl Kind {
    pub(crate) fn structure(self) -> bool {
        matches!(self, Self::Nexus)
    }

    pub(crate) fn hero(self) -> Option<Hero> {
        match self {
            Self::Hero(hero) => Some(hero),
            Self::Nexus => None,
        }
    }


    fn stats(self) -> Option<&'static Stats> {
        match self {
            Self::Hero(hero) => Some(hero.stats()),
            Self::Nexus => None,
        }
    }
    fn radius(self) -> f32 {
        match self {
            Self::Nexus => 44.,
            _ => 20.,
        }
    }
    pub(crate) fn health(self) -> f32 {
        match self {
            Self::Hero(hero) => hero.stats().health,
            Self::Nexus => 4000.,
        }
    }
    fn speed(self) -> f32 {
        match self {
            Self::Hero(hero) => hero.stats().speed,
            Self::Nexus => 0.,
        }
    }
    fn reach(self) -> f32 {
        match self {
            Self::Hero(hero) => hero.stats().reach,
            Self::Nexus => 0.,
        }
    }
    fn attack(self) -> (f32, f32) {
        match self {
            Self::Hero(hero) => (hero.stats().ad, 1.0),
            Self::Nexus => (0., 1.),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Unit {
    pub(crate) kind: Kind,
    pub(crate) side: Side,
    pub(crate) position: Point,
    pub(crate) health: f32,
    attack: f32,
    pub(crate) facing: Point,
    pub(crate) moving: bool,
    pub(crate) attack_animation: f32,
    pub(crate) cast_animation: f32,
    pub(crate) cast_slot: u32,
    pub(crate) cast_point: Point,
    pub(crate) q: f32,
    pub(crate) e: f32,
    pub(crate) w: f32,
    pub(crate) r: f32,
    pub(crate) status: Status,
    pub(crate) respawn: f32,
}

impl Unit {
    fn new(kind: Kind, side: Side, position: Point) -> Self {
        Self {
            kind,
            side,
            position,
            health: kind.health(),
            attack: 0.,
            facing: Point::at(side.advance(), 0.),
            moving: false,
            attack_animation: 0.,
            cast_animation: 0.,
            cast_slot: 0,
            cast_point: position,
            q: 0.,
            e: 0.,
            w: 0.,
            r: 0.,
            status: Status::default(),
            respawn: 0.,
        }
    }
    pub(crate) fn attack_range(&self) -> f32 {
        self.reach() + self.status.longshot.value()
    }

    fn reach(&self) -> f32 {
        self.kind.reach()
    }
    pub(crate) fn alive(self) -> bool {
        self.health > 0.
    }
    fn update(&mut self, dt: f32) {
        self.status.tick(dt);
        self.moving = false;
        self.attack_animation = (self.attack_animation - dt / 0.35).max(0.);
        self.cast_animation = (self.cast_animation - dt / 0.72).max(0.);
        for timer in [
            &mut self.attack,
            &mut self.q,
            &mut self.w,
            &mut self.e,
            &mut self.r,
        ] {
            *timer = (*timer - dt).max(0.);
        }
    }
    fn walk(&mut self, arena: Arena, destination: Point, dt: f32) {
        let delta = arena.waypoint(self.position, destination) - self.position;
        let speed =
            self.kind.speed() * (1. - self.status.slow.value());
        let next = (self.position + delta.direction() * delta.length().min(speed * dt)).lane();
        let motion = next - self.position;
        self.moving = motion.length() > 0.01;
        if self.moving && self.cast_animation < 0.7 {
            self.facing = motion.direction();
        }
        self.position = next;
    }
}

#[derive(Clone)]
pub(crate) struct Shot {
    pub(crate) side: Side,
    pub(crate) position: Point,
    pub(crate) velocity: Point,
    source: usize,
    damage: Damage,
    remaining: f32,
    skill: Option<SkillHit>,
}

impl Shot {
    pub(crate) fn spell_tone(&self, game: &Game) -> Option<Tone> {
        self.skill.map(|_| {
            if game.units[self.source].kind.hero().is_some_and(Hero::solar) {
                Tone::Solar
            } else {
                Tone::Eclipse
            }
        })
    }
}

#[derive(Clone)]
pub(crate) struct Mark {
    pub(crate) from: Point,
    pub(crate) to: Point,
    pub(crate) kind: u8,
    remaining: f32,
}

#[derive(Clone)]
pub(crate) struct Game {
    pub(super) arena: Arena,
    homes: [Point; 2],
    spawns: [Point; HERO_COUNT],
    pub(super) damage_received: [f32; UNIT_COUNT],
    pub(crate) units: [Unit; UNIT_COUNT],
    pub(crate) destination: Point,
    pub(crate) target: Option<usize>,
    pub(crate) elapsed: f32,
    pub(crate) result: u32,
    pub(super) view_scale: f32,
    pub(super) top_down: bool,
    retreat: [bool; HERO_COUNT],
    patrol: [Option<Point>; HERO_COUNT],
    pub(crate) shots: Vec<Shot>,
    pub(crate) marks: Vec<Mark>,
    pub(crate) effects: Vec<Effect>,
    zones: Vec<Zone>,
    focus: [Trace; HERO_COUNT],
    projectile_group: u32,
    projectile_hits: [u32; UNIT_COUNT],
}

impl Game {


    #[cfg(test)]
    pub(crate) fn with_hero(hero: Hero) -> Self {
        let west = Point::at(157.,221.) * super::map::PLAN_SCALE;
        Self::on_map(hero, Arena::West, [west, Point::at(WORLD_WIDTH-west.x,west.y)])
    }

    pub(super) fn on_map(hero: Hero, arena: Arena, bases: [Point; 2]) -> Self {
        let homes = bases.map(|p| p + Point::at(0.,64.));
        let opponent = match hero { Hero::One => Hero::Two, Hero::Two => Hero::One };
        let units = [
            Unit::new(Kind::Hero(hero), Side::Blue, homes[0]),
            Unit::new(Kind::Hero(opponent), Side::Red, homes[1]),
            Unit::new(Kind::Hero(hero), Side::Red, homes[1] + Point::at(-48.,0.)),
            Unit::new(Kind::Hero(opponent), Side::Red, homes[1] + Point::at(48.,0.)),
            Unit::new(Kind::Hero(opponent), Side::Blue, homes[0] + Point::at(-48.,0.)),
            Unit::new(Kind::Hero(hero), Side::Blue, homes[0] + Point::at(48.,0.)),
            Unit::new(Kind::Nexus, Side::Blue, bases[0]),
            Unit::new(Kind::Nexus, Side::Red, bases[1]),
        ];
        Self {
            damage_received: [0.; UNIT_COUNT],
            spawns: std::array::from_fn(|i| units[i].position),
            arena, homes, units,
            destination: homes[0],
            target: None,
            elapsed: 0.,
            result: 0,
            view_scale: 1.,
            top_down: false,
            retreat: [false; HERO_COUNT],
            patrol: std::array::from_fn(|i| (i != PLAYER).then(|| arena.patrol_point())),
            shots: Vec::new(),
            marks: Vec::new(),
            effects: Vec::new(),
            zones: Vec::new(),
            focus: [Trace::default(); HERO_COUNT],
            projectile_group: 0,
            projectile_hits: [0; UNIT_COUNT],
        }
    }

    pub(super) fn sees(&self, point: Point) -> bool {
        self.team_sees(self.units[PLAYER].side, point)
    }

    fn team_sees(&self, side: Side, point: Point) -> bool {
        self.units[..HERO_COUNT].iter().any(|unit| unit.side == side && unit.alive()
            && self.observer_sees(unit.position, point))
    }

    fn observer_sees(&self, origin: Point, point: Point) -> bool {
        self.in_sight_range(origin,point) && self.clear_sight(origin,point)
    }

    pub(super) fn in_sight_range(&self, origin: Point, point: Point) -> bool {
        let offset = point - origin;
        use super::geometry::{COS, SIN, ELEV_SIN};
        let projected = if self.top_down {
            offset
        } else {
            Point::at(COS * offset.x + SIN * offset.y, (-SIN * offset.x + COS * offset.y) * ELEV_SIN)
        };
        let radius = SIGHT_RADIUS_PX / self.view_scale;
        projected.x * projected.x + projected.y * projected.y <= radius * radius
    }

    fn clear_sight(&self, origin: Point, point: Point) -> bool {
        self.arena.clear_sight(origin, point)
    }

    pub(super) fn visible_unit(&self, unit: &Unit) -> bool {
        unit.side == self.units[PLAYER].side || (!unit.status.concealed() && self.sees(unit.position))
    }

    pub(crate) fn stop_player(&mut self) {
        self.target = None;
        self.destination = self.units[PLAYER].position;
        self.units[PLAYER].moving = false;
    }

    pub(crate) fn attack_unit_near(&mut self, cursor: Point) {
        let player = self.units[PLAYER];
        if self.result != 0 || !player.alive() { return; }
        let closest = self.units.iter().enumerate()
            .filter(|(_, u)| u.side != player.side && !u.kind.structure()
                && u.alive() && self.visible_unit(u))
            .min_by(|(_, a), (_, b)| a.position.distance(cursor).total_cmp(&b.position.distance(cursor)));
        if let Some((index, _)) = closest {
            self.target = Some(index);
        }
    }

    pub(crate) fn command(&mut self, point: Point) {
        if self.result != 0 || !self.units[PLAYER].alive() {
            return;
        }
        let valid_hit = |unit: &&Unit| {
            unit.alive()
                && unit.side == Side::Red
                && self.visible_unit(unit)
                && unit.position.distance(point) <= unit.kind.radius() + 9.
        };
        self.target = self
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| valid_hit(unit))
            .min_by(|(_, a), (_, b)| {
                a.position
                    .distance(point)
                    .total_cmp(&b.position.distance(point))
            })
            .map(|(index, _)| index);
        self.destination = self.arena.on_floor(point.lane());
    }

    fn reach(&self, a: usize, b: usize) -> bool {
        self.units[a].position.distance(self.units[b].position)
            <= self.units[a].attack_range()
                + self.units[b].kind.radius()
    }

    fn mark(&mut self, from: Point, to: Point, kind: u8, remaining: f32) {
        if self.marks.len() < 48 {
            self.marks.push(Mark {
                from,
                to,
                kind,
                remaining,
            });
        }
    }

    fn strike(&mut self, source: usize, victim: usize) {
        if self.units[source].attack > 0.
            || self.units[victim].status.concealed()
        {
            return;
        }
        let (base_damage, cooldown) = self.units[source].kind.attack();
        let damage = self.basic_damage(source, victim, base_damage);
        self.units[source].attack = cooldown / (1. + self.units[source].status.frenzy.value());
        let from = self.units[source].position;
        let to = self.units[victim].position;
        self.units[source].facing = (to - from).direction();
        self.units[source].attack_animation = 1.;
        let kind = if self.units[source].side == Side::Blue {
            0
        } else {
            1
        };
        self.mark(
            self.units[source].position,
            self.units[victim].position,
            kind,
            0.17,
        );
        self.hurt(source, victim, Damage::Physical(damage));
        self.after_basic(source, victim);
    }

    fn hurt(&mut self, source: usize, victim: usize, damage: Damage) {
        if self.result != 0
            || !self.units[victim].alive()
        {
            return;
        }
        let damage = self.defended_damage(source, victim, damage);
        let unit = &mut self.units[victim];

        let previous_health = unit.health;
        unit.health = (unit.health - damage).max(0.);
        if victim == PLAYER {
            self.damage_received[source] += previous_health - unit.health;
        }
        if unit.health == 0. {
            match victim {
                0..HERO_COUNT => unit.respawn = 5.,
                BLUE_NEXUS => self.result = 2,
                RED_NEXUS => self.result = 1,
                _ => {}
            }
            if victim == PLAYER || self.target == Some(victim) {
                self.target = None;
                self.destination = self.units[PLAYER].position;
            }
        }

    }

    pub(crate) fn cast(&mut self, source: usize, slot: u32, point: Point) {
        let before = self.units[source].cooldown(slot);
        let origin = self.units[source].position;
        self.execute_cast(source, slot, point);
        if self.units[source].cooldown(slot) > before {
            let caster = &mut self.units[source];
            caster.cast_animation = 1.;
            caster.cast_slot = slot;
            caster.cast_point = point;
            if point.distance(origin) > 1. {
                caster.facing = (point - origin).direction();
            }
        }
    }

    fn execute_cast(&mut self, source: usize, slot: u32, point: Point) {
        if let Kind::Hero(hero) = self.units[source].kind {
            self.cast_ability(source, hero, slot, point);
        }
    }

    pub(crate) fn step(&mut self, dt: f32) {
        if self.result != 0 || !dt.is_finite() || dt <= 0. {
            return;
        }
        let dt = dt.min(0.05);
        self.elapsed += dt;
        self.effects.retain_mut(|effect| {
            effect.t -= dt;
            effect.t > 0.
        });
        for focus in &mut self.focus {
            focus.tick(dt);
        }
        self.marks.retain_mut(|mark| {
            mark.remaining -= dt;
            mark.remaining > 0.
        });

        for i in 0..HERO_COUNT {
            let unit = &mut self.units[i];
            if unit.alive() {
                let home = self.homes[unit.side as usize];
                if unit.position.distance(home) <= 65. {
                    unit.health = (unit.health + 28. * dt).min(unit.kind.health());
                }
            } else {
                unit.respawn -= dt;
                if unit.respawn <= 0. {
                    *unit = Unit::new(unit.kind, unit.side, self.spawns[i]);
                    if i == PLAYER {
                        self.damage_received.fill(0.);
                        self.destination = unit.position;
                    }
                    if i != PLAYER {
                        self.retreat[i] = false;
                        self.patrol[i] = Some(self.arena.patrol_point());
                    }
                }
            }
        }

        for index in 0..UNIT_COUNT {
            self.units[index].update(dt);
        }
        self.update_zones(dt);

        self.update_projectiles(dt);


        for i in 0..UNIT_COUNT {
            if !self.units[i].alive() || self.result != 0 {
                continue;
            }
            match i {
                PLAYER => self.player_update(dt),
                1..HERO_COUNT => self.bot_update(i, dt),
                _ => {}
            }
        }

        if self.result == 0 && self.elapsed >= MATCH_LENGTH {
            self.result = RESULT_DRAW;
        }
    }

    fn player_update(&mut self, dt: f32) {
        if let Some(target) = self
            .target
            .filter(|&target| self.units[target].alive() && self.visible_unit(&self.units[target]))
        {
            self.move_or_strike(PLAYER, target, dt);
        } else if self.target.is_some() {
            self.stop_player();
        } else {
            self.units[PLAYER].walk(self.arena,self.destination, dt);
        }
    }

    fn bot_update(&mut self, actor: usize, dt: f32) {
        let bot = self.units[actor];
        let ratio = bot.health / bot.kind.health();
        if ratio < 0.3 { self.retreat[actor] = true; }
        if ratio > 0.82 { self.retreat[actor] = false; }

        let target = self.units[..HERO_COUNT].iter().enumerate()
            .filter(|(_, enemy)| enemy.alive() && enemy.side != bot.side && !enemy.status.concealed())
            .map(|(i, enemy)| (i, bot.position.distance(enemy.position)))
            .filter(|&(i, _)| self.team_sees(bot.side, self.units[i].position))
            .min_by(|a,b| a.1.total_cmp(&b.1)).map(|(i,_)| i);
        let attack_target = target.filter(|&enemy| {
            let position = self.units[enemy].position;
            bot.position.distance(position) <= 205. && self.clear_sight(bot.position, position)
        });
        if self.retreat[actor] {
            if let Some(enemy) = attack_target { self.bot_abilities(actor, enemy, ratio); }
            self.units[actor].walk(self.arena, self.homes[bot.side as usize], dt);
        } else if let Some(enemy) = target {
            if attack_target.is_some() {
                self.bot_abilities(actor, enemy, ratio);
                self.cast(actor, 0, self.units[enemy].position);
            }
            if self.units[enemy].alive() { self.move_or_strike(actor, enemy, dt); }
        } else if let Some(point) = self.patrol[actor] {
            self.units[actor].walk(self.arena, point, dt);
            if self.units[actor].position.distance(point) < 8. { self.patrol[actor] = None; }
        } else {
            self.move_or_strike(actor, bot.side.enemy().nexus(), dt);
        }
    }

    fn move_or_strike(&mut self, actor: usize, target: usize, dt: f32) {
        if self.reach(actor, target) && self.clear_sight(self.units[actor].position, self.units[target].position) {
            self.strike(actor, target);
        } else {
            let position = self.units[target].position;
            self.units[actor].walk(self.arena,position, dt);
        }
    }
}

#[cfg(test)]
mod tests;
