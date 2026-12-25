use pumpkin_plugin_api::{Player, Server, server::CommandSender as ServerSender, text::TextComponent};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::palette::{self, ARCANE_PURPLE, OK_GREEN, PaletteTheme, ROYAL_GOLD, SOFT_WHITE, TextFont, glyph};
use crate::ranks;

static CLEANED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum HeaderLogo {
    #[default]
    SimpleRoyal,
    EclipseCrown,
    ArcaneForge,
}

impl HeaderLogo {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "simple" | "royal" | "padrao" => Some(Self::SimpleRoyal),
            "eclipse" | "crown" => Some(Self::EclipseCrown),
            "arcane" | "roxo" => Some(Self::ArcaneForge),
            _ => None,
        }
    }
}

pub struct TabRow {
    pub rank: String,
    pub weight: i32,
    pub clan: Option<String>,
    pub vanished: bool,
    pub afk: bool,
    pub op_authed: bool,
}

pub struct HudRow {
    pub rank: String,
    pub xp: u64,
    pub balance: u64,
    pub clan: Option<String>,
    pub vanished: bool,
    pub frozen: bool,
    pub op_authed: bool,
    pub high_load: bool,
    pub event_chip: Option<String>,
}

pub async fn cleanup_legacy_once(server: &Server) {
    if !CLEANED.swap(true, Ordering::Relaxed) {
        server
            .execute_command("scoreboard objectives remove crimsonsb".to_string(), ServerSender::Console)
            .await;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_tab(
    player: &Player,
    row: &TabRow,
    logo: HeaderLogo,
    theme: PaletteTheme,
    font: TextFont,
    frame: usize,
    online: usize,
    max_p: usize,
    tps: f64,
    mspt: f64,
    ev_banner: Option<&str>,
) {
    let ping = player.get_ping();
    let (_, _, gold, frame_c) = theme.colors();
    let title = if theme == PaletteTheme::ScarletEclipse && ev_banner.is_some() {
        "🩸 ECLIPSE ESCARLATE 🩸"
    } else {
        match logo {
            HeaderLogo::SimpleRoyal => "♛ SIMPLESMP ♛",
            HeaderLogo::EclipseCrown => "⚔ ECLIPSE ROYAL ⚔",
            HeaderLogo::ArcaneForge => "❖ ARCANO & OURO ❖",
        }
    };

    let (a, b, c) = match frame % 3 {
        0 => (glyph::STAR, glyph::DIAMOND, glyph::ORNAMENT),
        1 => (glyph::DIAMOND, glyph::ORNAMENT, glyph::STAR),
        _ => (glyph::ORNAMENT, glyph::STAR, glyph::DIAMOND),
    };

    let mut header = TextComponent::text("\n")
        .add_child(palette::txt(&format!("{a} {b} {c}  "), gold, true))
        .add_child(palette::shimmer(title, theme, font, true, frame))
        .add_child(palette::txt(&format!("  {c} {b} {a}"), gold, true))
        .add_child(TextComponent::text("\n"))
        .add_child(palette::txt(
            &format!("{} {} {}", glyph::SPARK, palette::stylize("SMP • Clas • Economia • Eventos", font), glyph::SPARK),
            palette::MUTED_SLATE,
            false,
        ))
        .add_child(TextComponent::text("\n"));

    if let Some(line) = ev_banner {
        header = header
            .add_child(palette::shimmer(line, theme, font, true, frame + 4))
            .add_child(TextComponent::text("\n"));
    }
    header = header
        .add_child(palette::txt("⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯\n", frame_c, true));

    let tps_c = if tps >= 19.0 && mspt < 40.0 { OK_GREEN } else if tps >= 16.0 { ROYAL_GOLD } else { palette::ERR_RED };
    let ping_c = if ping <= 70 { OK_GREEN } else if ping <= 150 { ROYAL_GOLD } else { palette::ERR_RED };

    let footer = TextComponent::text("\n")
        .add_child(palette::txt("⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯\n", frame_c, true))
        .add_child(palette::txt(&format!("{} Online ", glyph::CROWN), gold, false))
        .add_child(palette::txt(&format!("{online}/{max_p}"), SOFT_WHITE, true))
        .add_child(palette::txt(&format!("  {}  ", glyph::DOT), frame_c, true))
        .add_child(palette::txt(&format!("{} Ping ", glyph::BOLT), gold, false))
        .add_child(palette::txt(&format!("{ping}ms\n"), ping_c, true))
        .add_child(palette::txt(&format!("{} TPS ", glyph::GEAR), gold, false))
        .add_child(palette::txt(&format!("{tps:.1} ({mspt:.1}ms)\n"), tps_c, true))
        .add_child(palette::txt(&format!("{a} {b} {c}  "), gold, true))
        .add_child(palette::txt("⎯⎯⎯⎯⎯⎯⎯⎯", frame_c, true))
        .add_child(palette::txt(&format!("  {c} {b} {a}\n"), gold, true));

    player.set_tab_list_header_footer(header, footer);

    let mut entry = TextComponent::text("")
        .add_child(palette::rank_tag(&row.rank, theme, font))
        .add_child(palette::txt(" │ ", frame_c, true));
    if let Some(tag) = &row.clan {
        entry = entry
            .add_child(palette::clan_tag(tag, font))
            .add_child(TextComponent::text(" "));
    }
    entry = entry.add_child(palette::txt(
        &player.get_name(),
        if row.op_authed { ROYAL_GOLD } else { SOFT_WHITE },
        row.op_authed,
    ));
    if row.afk {
        entry = entry.add_child(palette::txt(" [AFK]", palette::MUTED_SLATE, false));
    }
    if row.op_authed {
        entry = entry.add_child(palette::txt(&format!(" {}", glyph::SHIELD), OK_GREEN, false));
    }
    player.set_tab_list_name(Some(entry));
    player.set_tab_list_order(row.weight);
    player.set_tab_list_listed(!row.vanished);
}

pub fn render_actionbar(player: &Player, hud: &HudRow, base_theme: PaletteTheme, font: TextFont) {
    if hud.frozen {
        player.show_actionbar(palette::txt(
            &format!("{} CONGELADO PARA TELAGEM — AGUARDE A STAFF {}", glyph::SNOW, glyph::SNOW),
            palette::Rgb::new(110, 190, 255),
            true,
        ));
        return;
    }

    let (_, _, gold, frame_c) = base_theme.colors();
    let ping = player.get_ping();
    let ping_c = if hud.high_load {
        ROYAL_GOLD
    } else if ping <= 70 {
        OK_GREEN
    } else if ping <= 150 {
        ROYAL_GOLD
    } else {
        palette::ERR_RED
    };
    let sep = format!(" {} ", glyph::DOT);

    let mut bar = TextComponent::text("")
        .add_child(palette::rank_tag(&hud.rank, base_theme, font))
        .add_child(TextComponent::text(" "))
        .add_child(palette::txt(&ranks::bar_mini(hud.xp, &hud.rank), ARCANE_PURPLE, true));

    if let Some(tag) = &hud.clan {
        bar = bar
            .add_child(palette::txt(&sep, frame_c, true))
            .add_child(palette::clan_tag(tag, font));
    }

    bar = bar
        .add_child(palette::txt(&sep, frame_c, true))
        .add_child(palette::txt(&format!("{} ${}", glyph::STAR, hud.balance), gold, true))
        .add_child(palette::txt(&sep, frame_c, true))
        .add_child(palette::txt(
            &format!("{} {}ms", if hud.high_load { glyph::WARN } else { glyph::BOLT }, ping),
            ping_c,
            true,
        ));

    if let Some(chip) = &hud.event_chip {
        bar = bar
            .add_child(palette::txt(&sep, frame_c, true))
            .add_child(palette::gradient(chip, base_theme, font, true));
    }
    if hud.vanished {
        bar = bar
            .add_child(palette::txt(&sep, frame_c, true))
            .add_child(palette::txt(&format!("{} VANISH", glyph::GHOST), ARCANE_PURPLE, true));
    } else if hud.op_authed {
        bar = bar
            .add_child(palette::txt(&sep, frame_c, true))
            .add_child(palette::txt(&format!("{} 2FA", glyph::SHIELD), OK_GREEN, true));
    }

    player.show_actionbar(bar);
}
