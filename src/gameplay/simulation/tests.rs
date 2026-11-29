use super::*;

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
}

#[test]
fn every_card_casts_all_four_abilities_and_produces_visible_effects() {
    for hero in Hero::ALL {
        for slot in 0..4 {
            let mut game = Game::with_hero(hero);
            game.units[PLAYER].position = game.homes[0];
            game.units[BOT].position = game.homes[0] + Point::at(60., 0.);
            game.units[PLAYER].health = hero.stats().health * 0.19;
            game.cast(PLAYER, slot, game.units[BOT].position);
            let player = game.units[PLAYER];
            let times = hero.profile().cooldowns;
            assert!(
                player.cooldown(slot) > 0.
                    && player.cooldown(slot) <= times[[0, 2, 1, 3][slot as usize]],
                "{hero:?} slot {slot} did not activate"
            );
            assert_eq!(player.cast_slot, slot);
            assert!(player.cast_animation > 0.);
            let mut world_effect = !game.effects.is_empty();
            for _ in 0..60 {
                game.step(1. / 60.);
                world_effect |= !game.effects.is_empty();
            }
            assert!(
                world_effect || !game.zones.is_empty(),
                "{hero:?} slot {slot} did not generate a visual effect"
            );
            for _ in 0..180 {
                game.step(1. / 60.);
            }
            assert!(
                game.units
                    .iter()
                    .all(|unit| unit.health.is_finite() && unit.health >= 0.),
                "{hero:?} slot {slot} produced invalid health"
            );
        }
    }
}

#[test]
fn either_nexus_can_be_destroyed_from_the_start() {
    for (side, attacker, result) in [(Side::Red, PLAYER, 1), (Side::Blue, BOT, 2)] {
        let mut game = Game::with_hero(Hero::One);
        assert_eq!(game.units.len(), HERO_COUNT + 2);
        game.hurt(attacker, side.nexus(), Damage::Physical(10000.));
        assert_eq!(game.result, result);
    }
}

#[test]
fn match_draws_at_the_twenty_minute_limit() {
    let mut game = Game::with_hero(Hero::One);
    game.result = 0;
    game.elapsed = MATCH_LENGTH;
    game.step(0.05);
    assert_eq!(game.result, RESULT_DRAW);
}

#[test]
fn movement_and_aim_work_on_both_ends_of_the_bridge() {
    let mut game = Game::with_hero(Hero::One);
    let point = game.homes[1];
    game.command(point);
    near(game.destination.x, point.x);
    assert!(point.x > WORLD_WIDTH / 2.);
    let edge = Point::at(WORLD_WIDTH + 500., -25.).lane();
    near(edge.x, WORLD_WIDTH - 28.);
    near(edge.y, super::super::geometry::LANE_MIN_Y);
    let start = game.units[BLUE_NEXUS].position;
    game.units[PLAYER].position = start;
    game.cast(PLAYER, 1, start + Point::at(150., 0.));
    assert!(game.units[PLAYER].position.x < start.x);
    assert!(game.units[PLAYER].cast_animation > 0.);
}

#[test]
fn lane_duel_reaches_a_result_with_continuous_player_commands() {
    for hero in Hero::ALL {
        let mut game = Game::with_hero(hero);
        for frame in 0..=24010 {
            if frame % 10 == 0 && game.units[PLAYER].alive() {
                let p = game.units[PLAYER];
                let objective = Side::Red.nexus();
                let target = if game.units[BOT].alive() && p.position.distance(game.units[BOT].position) <= 205. { BOT } else { objective };
                let aim = game.units[target].position;
                if p.health < p.kind.health() * 0.3 {
                    game.command(game.homes[0]);
                } else {
                    game.command(aim);
                    if p.position.distance(aim) < 155. { game.cast(PLAYER, 0, aim); }
                }
            }
            game.step(0.05);
            if game.result != 0 { break; }
        }
        eprintln!("{hero:?}: {:.1} s, result {}", game.elapsed, game.result);
        assert_ne!(game.result, 0);
    }
}

#[test]
fn attack_order_selects_by_cursor_then_stop_cancels_pursuit() {
    let mut game = Game::with_hero(Hero::One);
    let point = game.homes[0] + Point::at(240., 0.);
    game.units[BOT].position = point;
    game.attack_unit_near(point);
    assert_eq!(game.target, Some(BOT));
    game.player_update(0.05);
    assert!(game.units[PLAYER].moving);
    game.stop_player();
    let stopped = game.units[PLAYER].position;
    game.player_update(0.05);
    near(stopped.distance(game.units[PLAYER].position), 0.);
    assert!(game.target.is_none() && !game.units[PLAYER].moving);
    game.units[BOT].status.hidden = 1.;
    game.attack_unit_near(point);
    assert!(game.target.is_none());
}

#[test]
fn enemies_become_visible_only_after_rounding_the_corner() {
    let mut game = Game::with_hero(Hero::One);
    let plan = |x, y| Point::at(x, y) * super::super::map::PLAN_SCALE;
    let target = plan(155., 103.);
    game.units[BOT].position = target;
    game.units[PLAYER].position = plan(139., 78.);
    game.units[PLAYER].facing = (target - game.units[PLAYER].position).direction();
    assert!(!game.sees(target));
    game.attack_unit_near(target);
    assert!(game.target.is_none());
    game.units[PLAYER].position = plan(139., 103.);
    game.units[PLAYER].facing = Point::at(1., 0.);
    assert!(game.sees(target));
    game.attack_unit_near(target);
    assert_eq!(game.target, Some(BOT));
    game.units[PLAYER].facing = Point::at(-1., 0.);
    assert!(game.sees(target));
    game.units[PLAYER].position = plan(139., 78.);
    assert!(!game.sees(target));
    game.player_update(0.016);
    assert!(game.target.is_none());
}

#[test]
fn sight_radius_matches_configured_screen_pixels() {
    let mut game = Game::with_hero(Hero::One);
    game.top_down = true;
    for ally in &mut game.units[1..HERO_COUNT] { ally.health = 0.; }
    game.view_scale = SIGHT_RADIUS_PX / 64.;
    let start = game.units[PLAYER].position;
    for direction in [Point::at(1., 0.), Point::at(-1., 0.), Point::at(0., 1.), Point::at(0., -1.)] {
        assert!(game.sees(start + direction * 63.9));
        assert!(!game.sees(start + direction * 64.1));
    }
}

#[test]
fn heroes_spawn_and_respawn_beside_their_own_nexus() {
    for arena in [Arena::West, Arena::East] {
        let bases = arena.bases();
        for actor in 0..HERO_COUNT {
            let mut game = Game::on_map(Hero::One, arena, bases);
            let unit = game.units[actor];
            let home = game.spawns[actor];
            assert!(home.distance(game.units[unit.side.nexus()].position) <= 80.);
            near(unit.position.distance(home),0.);
            game.units[actor].position = bases[1-unit.side as usize];
            game.units[actor].health = 0.;
            game.units[actor].respawn = 0.01;
            game.step(0.02);
            assert!(game.units[actor].alive());
            assert!(game.units[actor].position.distance(home) < 5.);
        }
    }
}

#[test]
fn death_recap_counts_health_lost_by_source_and_resets_on_respawn() {
    let mut game = Game::with_hero(Hero::One);
    let initial = game.units[PLAYER].health;
    for _ in 0..2 {
        game.hurt(BOT, PLAYER, Damage::Physical(30.));
    }
    let remaining = game.units[PLAYER].health;
    assert!(remaining < initial && remaining > 0.);
    near(game.damage_received[BOT], initial - remaining);
    game.hurt(RED_NEXUS, PLAYER, Damage::Physical(100000.));
    near(game.damage_received[RED_NEXUS], remaining);
    game.hurt(BOT, PLAYER, Damage::Physical(40.));
    near(game.damage_received[BOT], initial - remaining);
    near(game.units[PLAYER].respawn, 5.);
    for _ in 0..101 { game.step(0.05); }
    assert!(game.units[PLAYER].alive());
    assert_eq!(game.damage_received, [0.; UNIT_COUNT]);
}

#[test]
fn five_bots_follow_walkable_routes_into_the_middle() {
    for arena in [Arena::West, Arena::East] {
        let mut game = Game::on_map(Hero::One, arena, arena.bases());
        for side in [Side::Blue, Side::Red] {
            assert_eq!(game.units[..HERO_COUNT].iter().filter(|u| u.side == side).count(), 3);
        }
        for actor in 1..HERO_COUNT {
            let goal = game.patrol[actor].unwrap();
            assert!((WORLD_WIDTH/4. .. 3.*WORLD_WIDTH/4.).contains(&goal.x));
            assert!(arena.on_floor(goal).distance(goal) < 0.01);
        }
        for _ in 0..10 { game.step(0.05); }
        for actor in 1..HERO_COUNT {
            let p = game.units[actor].position;
            assert!(p.distance(game.spawns[actor]) > 1.);
            assert!(arena.on_floor(p).distance(p) < 0.01);
        }
    }
}

#[test]
fn teammates_share_vision_around_a_corner_in_both_directions() {
    let mut game = Game::with_hero(Hero::One);
    let plan = |x,y| Point::at(x,y) * super::super::map::PLAN_SCALE;
    let hidden = plan(139.,78.);
    let lookout = plan(139.,103.);
    let enemy = plan(155.,103.);
    for i in [PLAYER,4,5] { game.units[i].position = hidden; }
    game.units[BOT].position = enemy;
    assert!(!game.sees(enemy));
    game.units[4].position = lookout;
    assert!(game.visible_unit(&game.units[BOT]));
    game.units[4].health = 0.;
    assert!(!game.sees(enemy));
    game.units[PLAYER].position = lookout;
    assert!(!game.observer_sees(hidden,enemy));
    game.bot_update(5,0.05);
    let mut expected = Unit::new(game.units[5].kind, Side::Blue, hidden);
    expected.walk(game.arena,enemy,0.05);
    near(game.units[5].position.distance(expected.position),0.);
    game.units[BOT].status.hidden = 1.;
    assert!(!game.visible_unit(&game.units[BOT]));
}
