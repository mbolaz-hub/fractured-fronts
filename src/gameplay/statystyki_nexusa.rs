//! Ustawienia wspólne dla niebieskiego i czerwonego Nexusa.
use crate::characters::Stats;

pub(super) const NEXUS: Stats = Stats {
    health: 2000.0, // Początkowe i maksymalne HP
    armor: 0.0,     // Pancerz przeciw obrażeniom fizycznym
    speed: 0.0,     // Prędkość ruchu w jednostkach mapy na sekundę
    reach: 0.0,     // Zasięg podstawowego ataku w jednostkach mapy
    ad: 0.0,        // Obrażenia podstawowego ataku
};

// Promień używany przy wyborze celu i sprawdzaniu trafień.
pub(super) const RADIUS: f32 = 44.0;
// Czas między podstawowymi atakami w sekundach.
pub(super) const ATTACK_COOLDOWN: f32 = 1.0;
