//! ufg_ui — screens, on-screen elements, settings screen (SPEC.md 1.1).
//! Empty shell until its first task lands.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::LazyLock;

/// SPEC.md 13.6 — every text key in `data/strings/en.ron`. Screen code
/// takes its strings through these keys; `xtask lint-assets` fails on keys
/// that no Rust source uses yet (they belong in `data/strings/unused.txt`),
/// on `Text` literals that are not keys, and on duplicate keys.
pub const KEYS: &[&str] = &[
    "game.title",
    "menu.play",
    "menu.loadout",
    "menu.range",
    "menu.settings",
    "menu.quit",
    "menu.offline",
    "menu.host",
    "menu.servers",
    "menu.start",
    "menu.back",
    "menu.resume",
    "menu.leave",
    "menu.team_change",
    "menu.next_map",
    "menu.bots",
    "menu.bot_level",
    "menu.server_name",
    "menu.password",
    "menu.port",
    "menu.show_in_lan",
    "menu.mode",
    "menu.map",
    "menu.players",
    "menu.ping",
    "menu.sort",
    "menu.filter",
    "menu.refresh",
    "menu.direct_address",
    "menu.connecting",
    "menu.loading",
    "menu.cancel",
    "menu.scoreboard",
    "menu.match_end",
    "menu.vote",
    "menu.error",
    "menu.version",
    "menu.detect_again",
    "menu.skip_tutorial",
    "tab.game",
    "tab.graphics",
    "tab.audio",
    "tab.controls",
    "hud.mag_full",
    "hud.mag_more_than_half",
    "hud.mag_about_half",
    "hud.mag_low",
    "hud.mag_empty",
    "hud.auto",
    "hud.semi",
    "hud.signal_lost",
    "hud.killed_by",
    "hud.bomb_planted_a",
    "hud.bomb_planted_b",
    "hud.you_carry_the_bomb",
    "hud.round",
    "hud.score",
    "hud.unit",
    "hud.bot_tag",
    "hud.connection_problem",
    "tutorial.look",
    "tutorial.walk",
    "tutorial.sprint",
    "tutorial.crouch",
    "tutorial.lean_left",
    "tutorial.lean_right",
    "tutorial.vault",
    "tutorial.pick_rifle",
    "tutorial.aim",
    "tutorial.hit_target",
    "tutorial.reload",
    "tutorial.mag_check",
    "tutorial.fire_mode",
    "tutorial.throw",
    "tutorial.stab",
    "prompt.defuse",
    "prompt.plant",
    "prompt.use",
    "prompt.buy",
    "prompt.revive",
    "zombies.points",
    "zombies.round",
    "end.rounds_survived",
    "end.kills",
    "end.headshots",
    "end.downs",
    "end.revives",
    "end.points_earned",
];

/// `data/strings/en.ron`, parsed at the first use.
static STRINGS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    ron::from_str(include_str!("../../../data/strings/en.ron")).unwrap_or_else(|e| {
        tracing::error!("data/strings/en.ron: {e}");
        HashMap::new()
    })
});

/// SPEC.md 13.6 — the text for `key`. An unknown key is logged and returned
/// as it is, so that it is visible on the screen.
pub fn text(key: &str) -> &str {
    STRINGS.get(key).map_or_else(
        || {
            tracing::error!("no text for key {key:?} in data/strings/en.ron");
            key
        },
        String::as_str,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_text() {
        for key in KEYS {
            assert!(STRINGS.contains_key(*key), "{key}");
        }
        assert_eq!(STRINGS.len(), KEYS.len());
        assert_eq!(text("game.title"), "Recbreak");
    }
}
