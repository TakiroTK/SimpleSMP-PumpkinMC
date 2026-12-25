use pumpkin_plugin_api::{
    ItemStack, Player, Screen, Server,
    events::{EventHandler, EventRef, InventoryClickEvent},
    gui::Gui,
    item::ItemStackExt,
    server::CommandSender as ServerSender,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

use crate::audio;
use crate::cmds;
use crate::engine::SaveBucket;
use crate::palette::{self, ARCANE_PURPLE, ERR_RED, OK_GREEN, PaletteTheme, ROYAL_GOLD, SCARLET, TextFont, glyph};
use crate::{OP_PERM, flush_db, with_state};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopMode { Buy, Sell }

#[derive(Debug, Clone)]
pub enum Menu {
    Hub,
    Shop(ShopMode),
    Kits,
    Themes,
    Admin,
    Invsee(String),
    Vault(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredItem {
    pub id: String,
    pub count: u8,
}

pub struct Offer {
    pub slot: u32,
    pub id: &'static str,
    pub qty: u8,
    pub buy: u64,
    pub sell: u64,
    pub label: &'static str,
}

pub const OFFERS: &[Offer] = &[
    Offer { slot: 10, id: "minecraft:cooked_beef", qty: 32, buy: 150, sell: 75, label: "Bife Assado (32x)" },
    Offer { slot: 11, id: "minecraft:golden_apple", qty: 4, buy: 600, sell: 280, label: "Maçã Dourada (4x)" },
    Offer { slot: 12, id: "minecraft:enchanted_golden_apple", qty: 1, buy: 3500, sell: 1600, label: "Maçã Encantada" },
    Offer { slot: 13, id: "minecraft:wheat", qty: 32, buy: 120, sell: 75, label: "Trigo (32x)" },
    Offer { slot: 14, id: "minecraft:carrot", qty: 32, buy: 120, sell: 75, label: "Cenoura (32x)" },
    Offer { slot: 15, id: "minecraft:nether_wart", qty: 32, buy: 320, sell: 180, label: "Fungo do Nether (32x)" },
    Offer { slot: 16, id: "minecraft:oak_log", qty: 64, buy: 200, sell: 100, label: "Carvalho (64x)" },
    Offer { slot: 19, id: "minecraft:iron_ingot", qty: 16, buy: 400, sell: 220, label: "Ferro (16x)" },
    Offer { slot: 20, id: "minecraft:gold_ingot", qty: 16, buy: 550, sell: 300, label: "Ouro (16x)" },
    Offer { slot: 21, id: "minecraft:diamond_block", qty: 2, buy: 3200, sell: 1700, label: "Bloco Diamante (2x)" },
    Offer { slot: 22, id: "minecraft:netherite_ingot", qty: 2, buy: 5500, sell: 2800, label: "Netherite (2x)" },
    Offer { slot: 23, id: "minecraft:emerald", qty: 16, buy: 1200, sell: 650, label: "Esmeralda (16x)" },
    Offer { slot: 24, id: "minecraft:ender_pearl", qty: 16, buy: 750, sell: 320, label: "Pérola do Fim (16x)" },
    Offer { slot: 25, id: "minecraft:obsidian", qty: 32, buy: 600, sell: 280, label: "Obsidiana (32x)" },
    Offer { slot: 28, id: "minecraft:netherite_sword", qty: 1, buy: 6500, sell: 3000, label: "Espada Netherite" },
    Offer { slot: 29, id: "minecraft:netherite_pickaxe", qty: 1, buy: 6800, sell: 3200, label: "Picareta Netherite" },
    Offer { slot: 30, id: "minecraft:trident", qty: 1, buy: 7500, sell: 3400, label: "Tridente" },
    Offer { slot: 31, id: "minecraft:elytra", qty: 1, buy: 12000, sell: 5500, label: "Élitros" },
    Offer { slot: 32, id: "minecraft:firework_rocket", qty: 32, buy: 450, sell: 180, label: "Foguetes (32x)" },
    Offer { slot: 33, id: "minecraft:shulker_box", qty: 1, buy: 4000, sell: 1800, label: "Shulker Box" },
    Offer { slot: 34, id: "minecraft:totem_of_undying", qty: 1, buy: 3800, sell: 1600, label: "Totem Imortalidade" },
    Offer { slot: 40, id: "minecraft:beacon", qty: 1, buy: 15000, sell: 7000, label: "Beacon" },
    Offer { slot: 41, id: "minecraft:experience_bottle", qty: 32, buy: 900, sell: 350, label: "Frascos XP (32x)" },
];

const VAULT_IDS: &[&str] = &[
    "minecraft:diamond", "minecraft:diamond_block", "minecraft:netherite_ingot", "minecraft:netherite_scrap",
    "minecraft:ancient_debris", "minecraft:iron_ingot", "minecraft:iron_block", "minecraft:gold_ingot",
    "minecraft:gold_block", "minecraft:emerald", "minecraft:emerald_block", "minecraft:coal",
    "minecraft:redstone", "minecraft:lapis_lazuli", "minecraft:obsidian", "minecraft:crying_obsidian",
    "minecraft:cooked_beef", "minecraft:bread", "minecraft:golden_apple", "minecraft:enchanted_golden_apple",
    "minecraft:wheat", "minecraft:carrot", "minecraft:potato", "minecraft:nether_wart", "minecraft:sugar_cane",
    "minecraft:oak_log", "minecraft:spruce_log", "minecraft:cobblestone", "minecraft:stone",
    "minecraft:ender_pearl", "minecraft:blaze_rod", "minecraft:totem_of_undying", "minecraft:elytra",
    "minecraft:firework_rocket", "minecraft:trident", "minecraft:beacon", "minecraft:shulker_box",
    "minecraft:experience_bottle", "minecraft:nether_star", "minecraft:netherite_sword",
    "minecraft:netherite_pickaxe", "minecraft:netherite_axe", "minecraft:netherite_helmet",
    "minecraft:netherite_chestplate", "minecraft:netherite_leggings", "minecraft:netherite_boots",
    "minecraft:diamond_sword", "minecraft:diamond_pickaxe", "minecraft:diamond_axe",
    "minecraft:diamond_helmet", "minecraft:diamond_chestplate", "minecraft:diamond_leggings",
    "minecraft:diamond_boots", "minecraft:iron_sword", "minecraft:iron_pickaxe", "minecraft:bow",
    "minecraft:crossbow", "minecraft:arrow", "minecraft:shield", "minecraft:torch",
    "minecraft:ender_chest", "minecraft:chest", "minecraft:tnt", "minecraft:flint_and_steel",
    "minecraft:water_bucket", "minecraft:lava_bucket", "minecraft:apple", "minecraft:stone_sword",
    "minecraft:stone_pickaxe", "minecraft:golden_carrot", "minecraft:iron_hoe", "minecraft:bone_meal",
];

static OPEN: Mutex<Option<HashMap<String, Menu>>> = Mutex::new(None);

fn track(player: &str, m: Menu) {
    let mut g = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.get_or_insert_with(HashMap::new).insert(player.to_ascii_lowercase(), m);
}

fn current(player: &str) -> Option<Menu> {
    let g = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.as_ref().and_then(|m| m.get(&player.to_ascii_lowercase()).cloned())
}

fn bottom_slot(click: i16, top_size: i16) -> Option<u32> {
    let rel = click - top_size;
    if !(0..36).contains(&rel) {
        return None;
    }
    Some(if rel < 27 { (rel + 9) as u32 } else { (rel - 27) as u32 })
}

async fn identify(stack: &ItemStack) -> Option<String> {
    for &id in VAULT_IDS {
        if stack.matches_item(id).await {
            return Some(id.to_string());
        }
    }
    None
}

async fn icon(id: &str, qty: u8, label: String, color: palette::Rgb, bold: bool) -> ItemStack {
    let s = ItemStack::new(id, qty);
    s.set_custom_name(Some(palette::txt(&label, color, bold))).await;
    s
}

async fn border(gui: &Gui, rows: u32, theme: PaletteTheme) {
    let (corner, even, odd) = theme.glass_panes();
    let (_, _, _, frame_c) = theme.colors();
    for slot in 0u32..(rows * 9) {
        let (r, c) = (slot / 9, slot % 9);
        if r == 0 || r == rows - 1 || c == 0 || c == 8 {
            let pid = if (r == 0 || r == rows - 1) && (c == 0 || c == 8) {
                corner
            } else if (r + c).is_multiple_of(2) {
                even
            } else {
                odd
            };
            gui.set_item(slot, icon(pid, 1, glyph::SPARK.into(), frame_c, false).await).await;
        }
    }
}

pub async fn open_hub(player: &Player, theme: PaletteTheme, font: TextFont) {
    let pn = player.get_name();
    let (bal, rank, clan, ev) = with_state(|s| {
        let pr = s.profiles.get(&pn.to_ascii_lowercase());
        (
            pr.map(|p| p.balance).unwrap_or(500),
            pr.map(|p| p.rank.clone()).unwrap_or_else(|| "Viajante".into()),
            pr.and_then(|p| p.clan.clone()),
            s.events.banner(),
        )
    });
    let gui = Gui::new(Screen::Generic9x3, palette::gradient("♛ Central SimpleSMP ♛", theme, font, true));
    border(&gui, 3, theme).await;

    gui.set_item(4, icon("minecraft:nether_star", 1, format!("♛ {pn} • {rank} • ${bal}"), ROYAL_GOLD, true).await).await;
    gui.set_item(10, icon("minecraft:emerald", 1, "🛒 Loja: Comprar".into(), OK_GREEN, true).await).await;
    gui.set_item(11, icon("minecraft:gold_ingot", 1, "💰 Loja: Vender".into(), ROYAL_GOLD, true).await).await;
    gui.set_item(12, icon("minecraft:iron_sword", 1, "⚔ Kits do Servidor".into(), SCARLET, true).await).await;
    gui.set_item(13, icon("minecraft:ender_chest", 1, "◈ Baú do Fim Virtual".into(), ARCANE_PURPLE, true).await).await;
    gui.set_item(14, icon("minecraft:beacon", 1, ev.unwrap_or_else(|| "✦ Evento / Spawn".into()), palette::Rgb::new(255, 130, 175), true).await).await;
    gui.set_item(15, icon("minecraft:experience_bottle", 1, "♛ Subir Rank (/rankup)".into(), ROYAL_GOLD, true).await).await;
    gui.set_item(
        16,
        icon(
            "minecraft:shield",
            1,
            match clan {
                Some(t) => format!("🛡 Clã [{t}]"),
                None => "🛡 /clan criar <TAG> <Nome>".into(),
            },
            ARCANE_PURPLE,
            true,
        )
        .await,
    )
    .await;

    track(&pn, Menu::Hub);
    player.open_gui(gui).await;
}

pub async fn open_kits(player: &Player, theme: PaletteTheme, font: TextFont) {
    let gui = Gui::new(Screen::Generic9x3, palette::gradient("⚔ Kits SimpleSMP ⚔", theme, font, true));
    border(&gui, 3, theme).await;
    gui.set_item(10, icon("minecraft:iron_sword", 1, "⚔ Kit Inicial (30m)".into(), palette::SOFT_WHITE, true).await).await;
    gui.set_item(12, icon("minecraft:diamond_sword", 1, "🛡 Kit Combate PvP (30m)".into(), SCARLET, true).await).await;
    gui.set_item(14, icon("minecraft:iron_pickaxe", 1, "⛏ Kit Minerador (30m)".into(), ARCANE_PURPLE, true).await).await;
    gui.set_item(16, icon("minecraft:golden_carrot", 1, "🌱 Kit Fazendeiro (30m)".into(), ROYAL_GOLD, true).await).await;
    track(&player.get_name(), Menu::Kits);
    player.open_gui(gui).await;
}

pub async fn open_shop(player: &Player, mode: ShopMode, bal: u64, theme: PaletteTheme, font: TextFont) {
    let title = match mode {
        ShopMode::Buy => "❖ Loja SimpleSMP • COMPRAR ❖",
        ShopMode::Sell => "❖ Loja SimpleSMP • VENDER ❖",
    };
    let gui = Gui::new(Screen::Generic9x6, palette::gradient(title, theme, font, true));
    border(&gui, 6, theme).await;

    gui.set_item(4, icon("minecraft:sunflower", 1, format!("✦ Saldo: ${bal} Rubis"), ROYAL_GOLD, true).await).await;
    gui.set_item(48, icon("minecraft:crimson_sign", 1, "◈ /sell • /sellall • /menu".into(), ARCANE_PURPLE, false).await).await;
    let (tid, ttxt, tc) = match mode {
        ShopMode::Buy => ("minecraft:emerald", "🔄 COMPRAR (Clique p/ VENDER)", OK_GREEN),
        ShopMode::Sell => ("minecraft:gold_ingot", "🔄 VENDER (Clique p/ COMPRAR)", ROYAL_GOLD),
    };
    gui.set_item(49, icon(tid, 1, ttxt.into(), tc, true).await).await;
    gui.set_item(50, icon("minecraft:nether_star", 1, "✦ Entrega Imediata ✦".into(), ROYAL_GOLD, true).await).await;

    for o in OFFERS {
        let (lbl, col) = match mode {
            ShopMode::Buy => (format!("🛒 {} — ${}", o.label, o.buy), ROYAL_GOLD),
            ShopMode::Sell => (format!("💰 {} — +${}", o.label, o.sell), OK_GREEN),
        };
        gui.set_item(o.slot, icon(o.id, o.qty, lbl, col, true).await).await;
    }

    track(&player.get_name(), Menu::Shop(mode));
    player.open_gui(gui).await;
}

pub async fn open_themes(player: &Player, current_t: PaletteTheme, font: TextFont) {
    let gui = Gui::new(Screen::Generic9x3, palette::gradient("🎨 Temas SimpleSMP 🎨", current_t, font, true));
    border(&gui, 3, current_t).await;
    let items = [
        (10u32, "minecraft:nether_star", PaletteTheme::ObsidianRoyal, "Obsidiana Real (Padrão)"),
        (11u32, "minecraft:red_nether_bricks", PaletteTheme::ScarletEclipse, "Eclipse Escarlate"),
        (13u32, "minecraft:gold_block", PaletteTheme::GildedShadow, "Sombra Dourada"),
        (15u32, "minecraft:amethyst_shard", PaletteTheme::AmethystBlood, "Ametista & Sangue"),
        (16u32, "minecraft:redstone_block", PaletteTheme::CrimsonAsh, "Cinza & Carmesim"),
    ];
    for (slot, iid, tk, lbl) in items {
        let s = ItemStack::new(iid, 1);
        let mark = if tk == current_t { " ✔" } else { "" };
        s.set_custom_name(Some(palette::gradient(&format!("{lbl}{mark}"), tk, font, true))).await;
        gui.set_item(slot, s).await;
    }
    track(&player.get_name(), Menu::Themes);
    player.open_gui(gui).await;
}

pub async fn open_admin(player: &Player, theme: PaletteTheme, font: TextFont) {
    let (maint, lock, eclipse, snd) = with_state(|s| {
        (s.core.maintenance, s.core.chat_locked, s.events.is_eclipse_or_blood(), s.core.sound_enabled)
    });
    let gui = Gui::new(Screen::Generic9x3, palette::gradient("🛡 Painel Staff SimpleSMP 🛡", theme, font, true));
    border(&gui, 3, theme).await;

    gui.set_item(10, icon(if maint { "minecraft:redstone_torch" } else { "minecraft:lever" }, 1, format!("Manutenção: {}", if maint { "ON" } else { "OFF" }), if maint { ERR_RED } else { OK_GREEN }, true).await).await;
    gui.set_item(11, icon("minecraft:barrier", 1, format!("Chat Global: {}", if lock { "TRAVADO" } else { "ABERTO" }), if lock { ERR_RED } else { OK_GREEN }, true).await).await;
    gui.set_item(12, icon("minecraft:ender_eye", 1, format!("Eclipse 2x: {}", if eclipse { "PARAR" } else { "INICIAR 10m" }), ARCANE_PURPLE, true).await).await;
    gui.set_item(13, icon("minecraft:feather", 1, "Executar ClearLag".into(), ROYAL_GOLD, true).await).await;
    gui.set_item(14, icon("minecraft:ender_pearl", 1, "Puxar Todos (TpAll)".into(), SCARLET, true).await).await;
    gui.set_item(15, icon("minecraft:painting", 1, "Seletor de Temas".into(), ARCANE_PURPLE, true).await).await;
    gui.set_item(16, icon("minecraft:chest", 1, format!("Salvar DB (Som: {})", if snd { "ON" } else { "OFF" }), OK_GREEN, true).await).await;

    track(&player.get_name(), Menu::Admin);
    player.open_gui(gui).await;
}

pub async fn open_invsee(staff: &Player, target: &Player, theme: PaletteTheme, font: TextFont) {
    let tn = target.get_name();
    let gui = Gui::new(Screen::Generic9x5, palette::gradient(&format!("👁 InvSee: {tn}"), theme, font, true));
    let pinv = target.get_inventory();
    let inv = pinv.as_inventory();
    for slot in 0u32..36 {
        if let Some(st) = inv.get_item(slot) {
            gui.set_item(slot, st).await;
        }
    }
    for (i, piece) in pinv.get_armor_contents().into_iter().take(4).enumerate() {
        if let Some(pc) = piece {
            gui.set_item(36 + i as u32, pc).await;
        }
    }
    if let Some(off) = pinv.get_off_hand() {
        gui.set_item(40, off).await;
    }
    gui.set_item(42, icon("minecraft:paper", 1, "Cima: PEGAR • Baixo: ENVIAR".into(), ROYAL_GOLD, true).await).await;
    gui.set_item(44, icon("minecraft:barrier", 1, "Limpar Inventário do Alvo".into(), ERR_RED, true).await).await;

    track(&staff.get_name(), Menu::Invsee(tn));
    staff.open_gui(gui).await;
}

pub async fn open_vault(viewer: &Player, owner: &str, theme: PaletteTheme, font: TextFont) {
    let title = if viewer.get_name().eq_ignore_ascii_case(owner) {
        "◈ Seu Baú do Fim ◈".into()
    } else {
        format!("👁 EnderSee: {owner}")
    };
    let gui = Gui::new(Screen::Generic9x3, palette::gradient(&title, theme, font, true));
    let items = with_state(|s| s.vault_copy(owner));
    for (slot, opt) in items.into_iter().take(27).enumerate() {
        if let Some(sv) = opt {
            gui.set_item(slot as u32, ItemStack::new(&sv.id, sv.count)).await;
        }
    }
    track(&viewer.get_name(), Menu::Vault(owner.to_string()));
    viewer.open_gui(gui).await;
}

async fn is_verified_staff(player: &Player) -> bool {
    let is_op = player.has_permission(OP_PERM.to_string()).await;
    is_op && with_state(|s| s.auth.op_verified.contains(&player.get_name().to_ascii_lowercase()))
}

async fn take_items(player: &Player, id: &str, qty: u32) -> bool {
    let pinv = player.get_inventory();
    let inv = pinv.as_inventory();
    if inv.count_item(id) < qty {
        return false;
    }
    let rem = inv.remove_by_id(id.to_string(), qty).await;
    pinv.sync();
    rem == 0
}

pub struct MenuClickHandler;

impl EventHandler<InventoryClickEvent> for MenuClickHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, InventoryClickEvent>) {
        let (player, slot) = {
            let Ok(ev) = event.get() else { return; };
            (ev.player, ev.slot)
        };
        let name = player.get_name();
        let Some(menu) = current(&name) else { return; };
        let _ = event.update(|c| c.cancelled = true);
        if slot < 0 {
            return;
        }
        let us = slot as u32;

        match menu {
            Menu::Hub => {
                let (theme, font, bal, spawn, ev_spawn) = with_state(|s| {
                    let b = s.profiles.get(&name.to_ascii_lowercase()).map(|p| p.balance).unwrap_or(500);
                    (s.theme, s.font, b, s.spawn.clone(), s.event_spawn.clone())
                });
                match us {
                    10 => open_shop(&player, ShopMode::Buy, bal, theme, font).await,
                    11 => open_shop(&player, ShopMode::Sell, bal, theme, font).await,
                    12 => open_kits(&player, theme, font).await,
                    13 => open_vault(&player, &name, theme, font).await,
                    14 => {
                        if let Some(loc) = ev_spawn.or(spawn)
                            && let Some(w) = server.get_world_by_name(&loc.world)
                        {
                            player.teleport((loc.x, loc.y, loc.z), Some(loc.yaw), Some(loc.pitch), w).await;
                            player.show_actionbar(palette::toast(theme, font, glyph::STAR, "Teleportado!"));
                        } else {
                            player.show_actionbar(palette::err_bar("Nenhum spawn ou local de evento definido."));
                        }
                    }
                    15 => {
                        let msg = cmds::try_rankup(&player, &server).await;
                        player.show_actionbar(palette::toast(theme, font, glyph::CROWN, &msg));
                    }
                    16 => {
                        let info = with_state(|s| {
                            s.guilds.of(&name).map(|g| format!("[{}] {} • {}m • {}pts", g.tag, g.name, g.members.len(), g.points))
                        });
                        player.show_actionbar(palette::toast(
                            theme,
                            font,
                            glyph::SHIELD,
                            &info.unwrap_or_else(|| "Use /clan criar <TAG> <Nome>".into()),
                        ));
                    }
                    _ => {}
                }
            }
            Menu::Kits => {
                let k = match us {
                    10 => Some("inicial"),
                    12 => Some("combate"),
                    14 => Some("minerador"),
                    16 => Some("fazendeiro"),
                    _ => None,
                };
                if let Some(kit) = k {
                    let (t, f) = with_state(|s| (s.theme, s.font));
                    match cmds::deliver_kit(&player, kit).await {
                        Ok(m) => player.show_actionbar(palette::toast(t, f, glyph::CHECK, &m)),
                        Err(e) => player.show_actionbar(palette::err_bar(&e)),
                    }
                }
            }
            Menu::Themes => {
                let picked = match us {
                    10 => Some(PaletteTheme::ObsidianRoyal),
                    11 => Some(PaletteTheme::ScarletEclipse),
                    13 => Some(PaletteTheme::GildedShadow),
                    15 => Some(PaletteTheme::AmethystBlood),
                    16 => Some(PaletteTheme::CrimsonAsh),
                    _ => None,
                };
                if let Some(nt) = picked {
                    let font = with_state(|s| {
                        s.theme = nt;
                        s.core.mark(SaveBucket::Ranks);
                        s.font
                    });
                    player.show_actionbar(palette::toast(nt, font, glyph::STAR, &format!("Tema: {nt:?}")));
                    open_themes(&player, nt, font).await;
                }
            }
            Menu::Admin => {
                if !is_verified_staff(&player).await {
                    return;
                }
                let (t, f) = with_state(|s| (s.theme, s.font));
                match us {
                    10 => {
                        let on = with_state(|s| { s.core.maintenance = !s.core.maintenance; s.core.maintenance });
                        player.show_actionbar(palette::toast(t, f, glyph::WARN, if on { "Manutenção ATIVA" } else { "Manutenção OFF" }));
                        open_admin(&player, t, f).await;
                    }
                    11 => {
                        let on = with_state(|s| { s.core.chat_locked = !s.core.chat_locked; s.core.chat_locked });
                        player.show_actionbar(palette::toast(t, f, glyph::LOCK, if on { "Chat TRAVADO" } else { "Chat ABERTO" }));
                        open_admin(&player, t, f).await;
                    }
                    12 => {
                        let (started, snd) = with_state(|s| {
                            if s.events.is_eclipse_or_blood() {
                                s.events.stop();
                                (false, s.core.sound_enabled)
                            } else {
                                s.events.start("eclipse", Some(600));
                                (true, s.core.sound_enabled)
                            }
                        });
                        if started {
                            audio::broadcast(&server, "minecraft:entity.wither.spawn", 0.5, 0.85, snd).await;
                            for pl in server.get_all_players() {
                                pl.send_title_animation(10, 65, 15);
                                pl.show_title(palette::gradient("ECLIPSE ESCARLATE", PaletteTheme::ScarletEclipse, f, true));
                                pl.show_subtitle(palette::txt("2x XP & RUBIS por 10 minutos!", ROYAL_GOLD, true));
                            }
                        } else {
                            for pl in server.get_all_players() {
                                pl.show_actionbar(palette::toast(t, f, glyph::STAR, "Eclipse encerrado pela Staff."));
                            }
                        }
                        open_admin(&player, t, f).await;
                    }
                    13 => {
                        server.execute_command("kill @e[type=item]".to_string(), ServerSender::Console).await;
                        for pl in server.get_all_players() {
                            pl.show_actionbar(palette::toast(t, f, glyph::GEAR, "ClearLag executado!"));
                        }
                    }
                    14 => {
                        let pos = player.get_position();
                        let yaw = player.get_yaw();
                        let pitch = player.get_pitch();
                        let world_name = player.get_world().get_name();
                        for pl in server.get_all_players() {
                            if pl.get_name() != name
                                && with_state(|s| s.auth.is_authed(&pl.get_name()))
                                && let Some(w) = server.get_world_by_name(&world_name)
                            {
                                pl.teleport(pos, Some(yaw), Some(pitch), w).await;
                                pl.show_actionbar(palette::toast(t, f, glyph::BOLT, "Puxado para o evento!"));
                            }
                        }
                    }
                    15 => open_themes(&player, t, f).await,
                    16 => {
                        flush_db(true);
                        player.show_actionbar(palette::toast(t, f, glyph::CHECK, "Banco salvo em disco!"));
                    }
                    _ => {}
                }
            }
            Menu::Shop(mode) => {
                if us == 49 {
                    let nm = match mode { ShopMode::Buy => ShopMode::Sell, ShopMode::Sell => ShopMode::Buy };
                    let (bal, t, f) = with_state(|s| (s.profile_mut(&name).balance, s.theme, s.font));
                    open_shop(&player, nm, bal, t, f).await;
                    return;
                }
                let Some(o) = OFFERS.iter().find(|x| x.slot == us) else { return; };
                match mode {
                    ShopMode::Buy => {
                        let (ok, bal, t, f) = with_state(|s| {
                            let b = s.profile_mut(&name).balance;
                            (b >= o.buy, b, s.theme, s.font)
                        });
                        if !ok {
                            player.show_actionbar(palette::err_bar(&format!("Faltam Rubis! Custa ${} (Saldo ${bal})", o.buy)));
                            return;
                        }
                        let pinv = player.get_inventory();
                        if !pinv.as_inventory().has_space_for(ItemStack::new(o.id, o.qty)).await {
                            player.show_actionbar(palette::err_bar("Inventário cheio!"));
                            return;
                        }
                        let _ = pinv.give_item(ItemStack::new(o.id, o.qty), false).await;
                        pinv.sync();
                        let nb = with_state(|s| {
                            let nb = { let pr = s.profile_mut(&name); pr.balance -= o.buy; pr.balance };
                            s.core.mark(SaveBucket::Economy);
                            nb
                        });
                        player.show_actionbar(palette::toast(t, f, glyph::CHECK, &format!("Comprou {} (-${}) • ${nb}", o.label, o.buy)));
                        open_shop(&player, ShopMode::Buy, nb, t, f).await;
                    }
                    ShopMode::Sell => {
                        let (t, f) = with_state(|s| (s.theme, s.font));
                        if !take_items(&player, o.id, o.qty as u32).await {
                            player.show_actionbar(palette::err_bar(&format!("Você não tem {}!", o.label)));
                            return;
                        }
                        let nb = with_state(|s| {
                            let nb = { let pr = s.profile_mut(&name); pr.balance = pr.balance.saturating_add(o.sell); pr.balance };
                            s.core.mark(SaveBucket::Economy);
                            nb
                        });
                        player.show_actionbar(palette::toast(t, f, glyph::STAR, &format!("Vendeu {} (+${}) • ${nb}", o.label, o.sell)));
                        open_shop(&player, ShopMode::Sell, nb, t, f).await;
                    }
                }
            }
            Menu::Invsee(tn) => {
                if !is_verified_staff(&player).await {
                    return;
                }
                let (t, f) = with_state(|s| (s.theme, s.font));
                let Some(target) = server.get_player_by_name(&tn) else {
                    player.show_actionbar(palette::err_bar("Jogador desconectou!"));
                    return;
                };
                if slot == 44 {
                    target.get_inventory().clear_all().await;
                    target.get_inventory().sync();
                    open_invsee(&player, &target, t, f).await;
                    return;
                }
                if (0..36).contains(&slot) {
                    let tp = target.get_inventory();
                    if let Some(it) = tp.as_inventory().remove_item(slot as u32).await {
                        tp.sync();
                        let sp = player.get_inventory();
                        let _ = sp.give_item(it, true).await;
                        sp.sync();
                        open_invsee(&player, &target, t, f).await;
                    }
                    return;
                }
                if let Some(ps) = bottom_slot(slot, 45) {
                    let sp = player.get_inventory();
                    if let Some(it) = sp.as_inventory().remove_item(ps).await {
                        sp.sync();
                        let tp = target.get_inventory();
                        let _ = tp.give_item(it, true).await;
                        tp.sync();
                        open_invsee(&player, &target, t, f).await;
                    }
                }
            }
            Menu::Vault(owner) => {
                if !name.eq_ignore_ascii_case(&owner) && !is_verified_staff(&player).await {
                    return;
                }
                let (t, f) = with_state(|s| (s.theme, s.font));
                if (0..27).contains(&slot) {
                    let taken = with_state(|s| {
                        let it = s.vault_mut(&owner)[slot as usize].take();
                        if it.is_some() {
                            s.core.mark(SaveBucket::Accounts);
                        }
                        it
                    });
                    if let Some(sv) = taken {
                        let pinv = player.get_inventory();
                        let _ = pinv.give_item(ItemStack::new(&sv.id, sv.count), true).await;
                        pinv.sync();
                        open_vault(&player, &owner, t, f).await;
                    }
                    return;
                }
                if let Some(ps) = bottom_slot(slot, 27) {
                    let pinv = player.get_inventory();
                    let inv = pinv.as_inventory();
                    let Some(st) = inv.get_item(ps) else { return; };
                    let Some(iid) = identify(&st).await else {
                        player.show_actionbar(palette::err_bar("Item não catalogado no Baú do Fim."));
                        return;
                    };
                    let cnt = st.get_count().await;
                    let ok = with_state(|s| {
                        let placed = {
                            let v = s.vault_mut(&owner);
                            if let Some(idx) = v.iter().position(|x| x.is_none()) {
                                v[idx] = Some(StoredItem { id: iid, count: cnt });
                                true
                            } else {
                                false
                            }
                        };
                        if placed {
                            s.core.mark(SaveBucket::Accounts);
                        }
                        placed
                    });
                    if !ok {
                        player.show_actionbar(palette::err_bar("Baú cheio (27/27)!"));
                        return;
                    }
                    let _ = inv.remove_item(ps).await;
                    pinv.sync();
                    open_vault(&player, &owner, t, f).await;
                }
            }
        }
    }
}
