pub mod audio;
pub mod cmds;
pub mod crypto;
pub mod engine;
pub mod events;
pub mod guard;
pub mod guilds;
pub mod hud;
pub mod menus;
pub mod palette;
pub mod ranks;

use pumpkin_plugin_api::{
    Context, Plugin, PluginMetadata, Server,
    events::{
        BlockBreakEvent, BlockPlaceEvent, EventHandler, EventPriority, EventRef, PlayerChatEvent,
        PlayerDeathEvent, PlayerInteractEvent, PlayerJoinEvent, PlayerLeaveEvent,
        PlayerMoveEvent,
    },
    permission::{Permission, PermissionDefault, PermissionLevel},
    scheduler,
    server::CommandSender as ServerSender,
    text::TextComponent,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

use engine::{CoreEngine, PerfMonitor, SaveBucket};
use events::{EventEngine, EventKind, EventNotice, Phase};
use guard::{Account, AuthGuard, AuthStage, ChatShield};
use guilds::GuildBook;
use hud::{HeaderLogo, HudRow, TabRow};
use menus::StoredItem;
use palette::{PaletteTheme, ROYAL_GOLD, SOFT_WHITE, TextFont, glyph};

pub const PLUGIN_ID: &str = "simplesmp";
pub const OP_PERM: &str = "simplesmp:internal.op_check";
const DB_PATH: &str = "data/simplesmp_db.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedLoc {
    pub world: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Debug, Clone)]
pub struct TpaReq {
    pub from: String,
    pub here: bool,
    pub expires: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketListing {
    pub id: u64,
    pub seller: String,
    pub item_id: String,
    pub count: u8,
    pub price: u64,
    pub created_at: u64,
}

impl Default for MarketListing {
    fn default() -> Self {
        Self {
            id: 0,
            seller: String::new(),
            item_id: String::new(),
            count: 1,
            price: 0,
            created_at: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AntiMoveSample {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub world: String,
    pub time_ms: u128,
    pub strikes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerProfile {
    pub balance: u64,
    pub rank: String,
    pub rank_weight: i32,
    pub rank_xp: u64,
    pub kills: u32,
    pub deaths: u32,
    pub blocks_mined: u64,
    pub crops_planted: u64,
    pub clan: Option<String>,
    pub vanished: bool,
    pub frozen: bool,
    pub muted: bool,
    pub afk: bool,
    pub spy: bool,
    pub hud: bool,
    pub homes: HashMap<String, SavedLoc>,
    pub last_loc: Option<SavedLoc>,
    pub last_reply: Option<String>,
    pub kit_cd: HashMap<String, u64>,
    pub last_daily: u64,
}

impl Default for PlayerProfile {
    fn default() -> Self {
        Self {
            balance: 500,
            rank: "Viajante".into(),
            rank_weight: 100,
            rank_xp: 0,
            kills: 0,
            deaths: 0,
            blocks_mined: 0,
            crops_planted: 0,
            clan: None,
            vanished: false,
            frozen: false,
            muted: false,
            afk: false,
            spy: false,
            hud: true,
            homes: HashMap::new(),
            last_loc: None,
            last_reply: None,
            kit_cd: HashMap::new(),
            last_daily: 0,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct PersistentDb {
    accounts: HashMap<String, Account>,
    trusted_ops: HashSet<String>,
    ip_salt: String,
    pass_secret: String,
    spawn: Option<SavedLoc>,
    event_spawn: Option<SavedLoc>,
    warps: HashMap<String, SavedLoc>,
    profiles: HashMap<String, PlayerProfile>,
    vaults: HashMap<String, Vec<Option<StoredItem>>>,
    guilds: GuildBook,
    theme: PaletteTheme,
    font: TextFont,
    logo: HeaderLogo,
    sound_enabled: bool,
    market: Vec<MarketListing>,
    market_next_id: u64,
}

impl Default for PersistentDb {
    fn default() -> Self {
        Self {
            accounts: HashMap::new(),
            trusted_ops: HashSet::new(),
            ip_salt: String::new(),
            pass_secret: String::new(),
            spawn: None,
            event_spawn: None,
            warps: HashMap::new(),
            profiles: HashMap::new(),
            vaults: HashMap::new(),
            guilds: GuildBook::default(),
            theme: PaletteTheme::ObsidianRoyal,
            font: TextFont::SmallCaps,
            logo: HeaderLogo::SimpleRoyal,
            sound_enabled: true,
            market: Vec::new(),
            market_next_id: 1,
        }
    }
}

pub struct SimpleState {
    pub core: CoreEngine,
    pub perf: PerfMonitor,
    pub auth: AuthGuard,
    pub shield: ChatShield,
    pub guilds: GuildBook,
    pub events: EventEngine,
    pub theme: PaletteTheme,
    pub font: TextFont,
    pub logo: HeaderLogo,
    pub spawn: Option<SavedLoc>,
    pub event_spawn: Option<SavedLoc>,
    pub warps: HashMap<String, SavedLoc>,
    pub profiles: HashMap<String, PlayerProfile>,
    pub vaults: HashMap<String, Vec<Option<StoredItem>>>,
    pub tpa: HashMap<String, TpaReq>,
    pub pass_secret: String,
    pub market: Vec<MarketListing>,
    pub market_next_id: u64,
    pub anti_move: HashMap<String, AntiMoveSample>,
}

impl Default for SimpleState {
    fn default() -> Self {
        Self {
            core: CoreEngine::default(),
            perf: PerfMonitor::default(),
            auth: AuthGuard::default(),
            shield: ChatShield::default(),
            guilds: GuildBook::default(),
            events: EventEngine::default(),
            theme: PaletteTheme::ObsidianRoyal,
            font: TextFont::SmallCaps,
            logo: HeaderLogo::SimpleRoyal,
            spawn: None,
            event_spawn: None,
            warps: HashMap::new(),
            profiles: HashMap::new(),
            vaults: HashMap::new(),
            tpa: HashMap::new(),
            pass_secret: crypto::random_hex::<24>(),
            market: Vec::new(),
            market_next_id: 1,
            anti_move: HashMap::new(),
        }
    }
}

impl SimpleState {
    pub fn profile_mut(&mut self, name: &str) -> &mut PlayerProfile {
        self.profiles.entry(name.to_ascii_lowercase()).or_default()
    }

    pub fn vault_mut(&mut self, owner: &str) -> &mut Vec<Option<StoredItem>> {
        let entry = self
            .vaults
            .entry(owner.to_ascii_lowercase())
            .or_insert_with(|| vec![None; 27]);
        if entry.len() < 27 {
            entry.resize(27, None);
        }
        entry
    }

    pub fn vault_copy(&self, owner: &str) -> Vec<Option<StoredItem>> {
        let mut out = self
            .vaults
            .get(&owner.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| vec![None; 27]);
        out.resize(27, None);
        out
    }

    #[inline]
    pub fn is_blocked(&self, name: &str) -> bool {
        let k = name.to_ascii_lowercase();
        !self.auth.is_authed(&k) || self.profiles.get(&k).is_some_and(|p| p.frozen)
    }

    fn export_db(&self) -> PersistentDb {
        PersistentDb {
            accounts: self.auth.accounts.clone(),
            trusted_ops: self.auth.trusted_ops.clone(),
            ip_salt: self.auth.ip_salt.clone(),
            pass_secret: self.pass_secret.clone(),
            spawn: self.spawn.clone(),
            event_spawn: self.event_spawn.clone(),
            warps: self.warps.clone(),
            profiles: self.profiles.clone(),
            vaults: self.vaults.clone(),
            guilds: GuildBook {
                guilds: self.guilds.guilds.clone(),
                member_of: self.guilds.member_of.clone(),
                invites: HashMap::new(),
            },
            theme: self.theme,
            font: self.font,
            logo: self.logo,
            sound_enabled: self.core.sound_enabled,
            market: self.market.clone(),
            market_next_id: self.market_next_id,
        }
    }

    fn import_db(&mut self, db: PersistentDb) {
        self.auth.accounts = db.accounts;
        self.auth.trusted_ops = db.trusted_ops;
        if db.ip_salt.is_empty() {
            self.auth.ip_salt = crypto::random_hex::<24>();
            self.core.mark(SaveBucket::Security);
        } else {
            self.auth.ip_salt = db.ip_salt;
        }
        if db.pass_secret.is_empty() {
            self.pass_secret = crypto::random_hex::<24>();
            self.core.mark(SaveBucket::Security);
        } else {
            self.pass_secret = db.pass_secret;
        }
        self.spawn = db.spawn;
        self.event_spawn = db.event_spawn;
        self.warps = db.warps;
        self.profiles = db.profiles;
        self.vaults = db.vaults;
        self.guilds = db.guilds;
        self.theme = db.theme;
        self.font = db.font;
        self.logo = db.logo;
        self.core.sound_enabled = db.sound_enabled;
        self.market = db.market;
        self.market_next_id = db.market_next_id.max(1);
    }
}

pub static STATE: Mutex<Option<SimpleState>> = Mutex::new(None);

pub fn with_state<T>(f: impl FnOnce(&mut SimpleState) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(g.get_or_insert_with(SimpleState::default))
}

fn load_db() {
    if let Ok(raw) = fs::read_to_string(DB_PATH) {
        match serde_json::from_str::<PersistentDb>(&raw) {
            Ok(db) => {
                let (accs, profs, clans) = (db.accounts.len(), db.profiles.len(), db.guilds.guilds.len());
                with_state(|s| s.import_db(db));
                info!("SimpleSMP DB carregado: {accs} contas, {profs} perfis, {clans} clãs.");
            }
            Err(e) => warn!("Falha ao ler {DB_PATH}: {e}"),
        }
    }
}

pub fn flush_db(force: bool) {
    let snap = with_state(|s| {
        if force || !s.core.dirty.is_empty() {
            let _ = s.core.drain_dirty();
            Some(s.export_db())
        } else {
            None
        }
    });
    if let Some(db) = snap
        && let Err(e) = CoreEngine::write_json_atomic(DB_PATH, &db)
    {
        warn!("Falha ao salvar {DB_PATH}: {e}");
    }
}

pub async fn handle_event_notice(
    server: &Server,
    notice: EventNotice,
    base_theme: PaletteTheme,
    font: TextFont,
    sound_on: bool,
) {
    match notice {
        EventNotice::Tick(left, ev_name, kind) => {
            let eff = if matches!(kind, EventKind::Eclipse | EventKind::Bloodmoon | EventKind::War) {
                PaletteTheme::ScarletEclipse
            } else {
                base_theme
            };
            if left <= 5 {
                audio::broadcast(server, "minecraft:block.note_block.hat", 0.5, 1.3, sound_on).await;
            }
            let msg = format!("{ev_name}: restam {left}s!");
            for pl in server.get_all_players() {
                pl.show_actionbar(palette::toast(eff, font, glyph::FIRE, &msg));
            }
        }
        EventNotice::Phase(phase, ev_name, kind) => {
            let eff = if matches!(kind, EventKind::Eclipse | EventKind::Bloodmoon | EventKind::War) {
                PaletteTheme::ScarletEclipse
            } else {
                base_theme
            };
            let snd = match phase {
                Phase::Active => "minecraft:event.raid.horn",
                _ => "minecraft:block.note_block.pling",
            };
            audio::broadcast(server, snd, 0.65, 1.0, sound_on).await;
            let sub = format!("Fase: {}", phase.label());
            for pl in server.get_all_players() {
                pl.send_title_animation(8, 55, 15);
                pl.show_title(palette::gradient(&ev_name, eff, font, true));
                pl.show_subtitle(palette::txt(&sub, ROYAL_GOLD, true));
            }
        }
        EventNotice::Ended(ev_name) => {
            audio::broadcast(server, "minecraft:block.note_block.bell", 0.55, 1.0, sound_on).await;
            for pl in server.get_all_players() {
                pl.send_title_animation(8, 55, 15);
                pl.show_title(palette::gradient("EVENTO ENCERRADO", base_theme, font, true));
                pl.show_subtitle(palette::txt(&format!("{ev_name} finalizado!"), ROYAL_GOLD, true));
            }
        }
    }
}

async fn notify_promotion(
    server: &Server,
    player_name: &str,
    new_rank: &str,
    bonus: u64,
    theme: PaletteTheme,
    font: TextFont,
    sound_on: bool,
) {
    if let Some(p) = server.get_player_by_name(player_name) {
        audio::play_at(server, &p, "minecraft:ui.toast.challenge_complete", 0.7, 1.0, sound_on).await;
        p.send_title_animation(5, 50, 15);
        p.show_title(palette::gradient(&format!("♛ {new_rank}"), theme, font, true));
        p.show_subtitle(palette::txt(&format!("Bônus de evolução: +${bonus} Rubis!"), ROYAL_GOLD, true));
    }
    let msg = format!("{player_name} evoluiu para {new_rank} (+${bonus})!");
    for pl in server.get_all_players() {
        pl.show_actionbar(palette::toast(theme, font, glyph::CROWN, &msg));
    }
}

// ---------- Event Handlers ----------
struct JoinHandler;
impl EventHandler<PlayerJoinEvent> for JoinHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        let player = {
            let Ok(ev) = event.get() else { return; };
            ev.player
        };
        let name = player.get_name();
        let is_op = player.has_permission(OP_PERM.to_string()).await;
        let pos = player.get_position();
        let join_loc = SavedLoc {
            world: player.get_world().get_name(),
            x: pos.0,
            y: pos.1,
            z: pos.2,
            yaw: player.get_yaw(),
            pitch: player.get_pitch(),
        };
        let cur_gm = player.get_gamemode();

        let (stage, auto_ip, maint_kick, left, has2, theme, font, hidden_list) = with_state(|s| {
            let maint = s.core.maintenance && !is_op;
            let (st, auto) = s.auth.begin(&name, None, is_op);
            let k = name.to_ascii_lowercase();
            if st != AuthStage::Authenticated {
                s.auth.lock_locs.insert(k.clone(), join_loc);
                s.auth.saved_gms.insert(k, cur_gm);
            }
            let hidden: Vec<String> = s
                .profiles
                .iter()
                .filter(|(_, pr)| pr.vanished)
                .map(|(n, _)| n.clone())
                .collect();
            (st, auto, maint, s.auth.secs_left(&name), s.auth.has_2fa(&name), s.theme, s.font, hidden)
        });

        if maint_kick {
            server
                .execute_command(format!("kick {name} Servidor em manutencao."), ServerSender::Console)
                .await;
            return;
        }

        for vname in hidden_list {
            if !vname.eq_ignore_ascii_case(&name)
                && let Some(vp) = server.get_player_by_name(&vname)
            {
                cmds::set_hidden(vp, &player, true);
            }
        }

        if with_state(|s| s.profile_mut(&name).vanished) {
            cmds::apply_vanish_fx(&server, &player).await;
        }

        let _ = event.update(|ev| {
            ev.join_message = palette::prefix(theme, font, &format!("{name} entrou no SimpleSMP."));
        });

        if stage == AuthStage::Authenticated {
            guard::release_lock(&player, cur_gm, theme, font, auto_ip).await;
            player.send_system_message(
                palette::card(theme, font, "SimpleSMP", &["Bem-vindo de volta!", "Abra a Central com /menu ou veja /ajuda."]),
                false,
            );
        } else {
            guard::apply_lock(&player, stage, left, has2, theme, font).await;
        }
    }
}

struct LeaveHandler;
impl EventHandler<PlayerLeaveEvent> for LeaveHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        let name = {
            let Ok(ev) = event.get() else { return; };
            ev.player.get_name()
        };
        with_state(|s| {
            s.auth.leave(&name);
            s.shield.on_leave(&name);
        });
    }
}

struct MoveGuard;
impl EventHandler<PlayerMoveEvent> for MoveGuard {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerMoveEvent>) {
        let (player, name, pos) = {
            let Ok(ev) = event.get() else { return; };
            let n = ev.player.get_name();
            let p = ev.player.get_position();
            (ev.player, n, p)
        };
        let (blocked, lp) = with_state(|s| (s.is_blocked(&name), s.auth.lock_locs.get(&name.to_ascii_lowercase()).cloned()));
        if blocked {
            let _ = event.update(|ev| ev.cancelled = true);
            if let Some(l) = lp {
                let (dx, dy, dz) = (pos.0 - l.x, pos.1 - l.y, pos.2 - l.z);
                if (dx * dx + dy * dy + dz * dz) > 0.05
                    && let Some(w) = server.get_world_by_name(&l.world)
                {
                    player.teleport((l.x, l.y, l.z), Some(l.yaw), Some(l.pitch), w).await;
                }
            }
            return;
        }

        if with_state(|s| s.profile_mut(&name).vanished) {
            return;
        }

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let world_name = player.get_world().get_name();
        let violation = with_state(|s| {
            let k = name.to_ascii_lowercase();
            let sample = s.anti_move.get(&k).cloned();
            let mut strikes = sample.as_ref().map(|x| x.strikes).unwrap_or(0);

            if let Some(last) = sample {
                if last.world == world_name {
                    let dx = pos.0 - last.x;
                    let dy = pos.1 - last.y;
                    let dz = pos.2 - last.z;
                    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                    let elapsed = now_ms.saturating_sub(last.time_ms).max(1);

                    // Reject impossible movement in less than one second.
                    // 18 blocks allows for fast vehicles and large client corrections.
                    if elapsed < 1000 && distance > 18.0 {
                        strikes = strikes.saturating_add(1);
                        s.shield.audit(&name, "ALTO", format!("AntiCheat: movimento impossivel ({distance:.1} blocos)"));
                    } else if elapsed >= 1000 {
                        strikes = strikes.saturating_sub(1);
                    }
                }
            }

            s.anti_move.insert(k, AntiMoveSample {
                x: pos.0,
                y: pos.1,
                z: pos.2,
                world: world_name,
                time_ms: now_ms,
                strikes,
            });
            strikes >= 5
        });

        if violation {
            let _ = event.update(|ev| ev.cancelled = true);
            server.execute_command(format!("kick {name} AntiCheat: movimento impossível detectado"), ServerSender::Console).await;
        }
    }
}

struct InteractGuard;
impl EventHandler<PlayerInteractEvent> for InteractGuard {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerInteractEvent>) {
        let name = {
            let Ok(ev) = event.get() else { return; };
            ev.player.get_name()
        };
        if with_state(|s| s.is_blocked(&name)) {
            let _ = event.update(|ev| ev.cancelled = true);
        }
    }
}

struct BreakHandler;
impl EventHandler<BlockBreakEvent> for BreakHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, BlockBreakEvent>) {
        let (name, block_id) = {
            let Ok(ev) = event.get() else { return; };
            let Some(p) = ev.player else { return; };
            (p.get_name(), ev.block)
        };
        if with_state(|s| s.is_blocked(&name)) {
            let _ = event.update(|ev| ev.cancelled = true);
            return;
        }
        let (coins, xp, cat) = ranks::block_reward(&block_id);
        let (promo, theme, font, snd) = with_state(|s| {
            let ev_mult = s.events.multiplier_for(cat);
            let p = {
                let pr = s.profile_mut(&name);
                pr.blocks_mined += 1;
                ranks::grant(pr, coins, xp, ev_mult)
            };
            if matches!(cat, "minerio" | "netherite")
                && let Some(g) = s.guilds.of_mut(&name)
            {
                g.points = g.points.saturating_add(1);
                s.core.mark(SaveBucket::Guilds);
            }
            s.core.mark(SaveBucket::Economy);
            (p, s.theme, s.font, s.core.sound_enabled)
        });
        if let Some((nr, bonus)) = promo {
            notify_promotion(&server, &name, nr, bonus, theme, font, snd).await;
        }
    }
}

struct PlaceHandler;
impl EventHandler<BlockPlaceEvent> for PlaceHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, BlockPlaceEvent>) {
        let (name, block_placed) = {
            let Ok(ev) = event.get() else { return; };
            (ev.player.get_name(), ev.block_placed)
        };
        if with_state(|s| s.is_blocked(&name)) {
            let _ = event.update(|ev| ev.cancelled = true);
            return;
        }
        if let Some((coins, xp)) = ranks::plant_reward(&block_placed) {
            let (promo, theme, font, snd) = with_state(|s| {
                let ev_mult = s.events.multiplier_for("colheita");
                let p = {
                    let pr = s.profile_mut(&name);
                    pr.crops_planted += 1;
                    ranks::grant(pr, coins, xp, ev_mult)
                };
                s.core.mark(SaveBucket::Economy);
                (p, s.theme, s.font, s.core.sound_enabled)
            });
            if let Some((nr, bonus)) = promo {
                notify_promotion(&server, &name, nr, bonus, theme, font, snd).await;
            }
        }
    }
}

struct DeathHandler;
impl EventHandler<PlayerDeathEvent> for DeathHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerDeathEvent>) {
        let (name, loc) = {
            let Ok(ev) = event.get() else { return; };
            let p = ev.player;
            let pos = p.get_position();
            (
                p.get_name(),
                SavedLoc {
                    world: p.get_world().get_name(),
                    x: pos.0,
                    y: pos.1,
                    z: pos.2,
                    yaw: p.get_yaw(),
                    pitch: p.get_pitch(),
                },
            )
        };
        with_state(|s| {
            let pr = s.profile_mut(&name);
            pr.deaths += 1;
            pr.last_loc = Some(loc);
            s.core.mark(SaveBucket::Accounts);
        });
    }
}

struct ChatHandler;
impl EventHandler<PlayerChatEvent> for ChatHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerChatEvent>) {
        let (player, name, msg) = {
            let Ok(ev) = event.get() else { return; };
            let n = ev.player.get_name();
            (ev.player, n, ev.message)
        };
        let is_op = player.has_permission(OP_PERM.to_string()).await;
        let (authed, frozen, muted, locked, rank, clan, theme, font, fw_err) = with_state(|s| {
            let k = name.to_ascii_lowercase();
            let authed = s.auth.is_authed(&k);
            let pr = s.profiles.get(&k);
            let frozen = pr.is_some_and(|x| x.frozen);
            let muted = pr.is_some_and(|x| x.muted);
            let rank = pr.map(|x| x.rank.clone()).unwrap_or_else(|| "Viajante".into());
            let clan = pr.and_then(|x| x.clan.clone());
            let fw = s.shield.check_chat(&name, &msg, s.core.slowchat_secs).err();
            (authed, frozen, muted, s.core.chat_locked, rank, clan, s.theme, s.font, fw)
        });

        let _ = event.update(|ev| ev.cancelled = true);
        if !authed {
            player.show_actionbar(palette::err_bar("Faça /login ou /register antes de falar!"));
            return;
        }
        if frozen {
            player.show_actionbar(palette::err_bar("Você está congelado para telagem!"));
            return;
        }
        if muted {
            player.show_actionbar(palette::err_bar("Você está silenciado!"));
            return;
        }
        if !is_op && (locked || fw_err.is_some()) {
            player.show_actionbar(palette::err_bar(&fw_err.unwrap_or_else(|| "Chat travado pela Staff.".into())));
            return;
        }

        info!("[CHAT] [{rank}] {name}: {msg}");
        let (_, _, gold, frame_c) = theme.colors();
        for rcpt in server.get_all_players() {
            let mut line = TextComponent::text("")
                .add_child(palette::rank_tag(&rank, theme, font))
                .add_child(palette::txt(" │ ", frame_c, true));
            if let Some(tag) = &clan {
                line = line
                    .add_child(palette::clan_tag(tag, font))
                    .add_child(TextComponent::text(" "));
            }
            line = line
                .add_child(palette::txt(&name, if is_op { ROYAL_GOLD } else { SOFT_WHITE }, is_op))
                .add_child(palette::txt(&format!(" {} ", glyph::ARROW), gold, true))
                .add_child(palette::txt(&msg, SOFT_WHITE, false));
            rcpt.send_system_message(line, false);
        }
    }
}

// ---------- Entry Point ----------
pub struct SimpleSmp;

impl Plugin for SimpleSmp {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: PLUGIN_ID.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["SimpleSMP".into()],
            description: env!("CARGO_PKG_DESCRIPTION").into(),
            dependencies: vec![],
            permissions: vec!["fs.read.data".into(), "fs.write.data".into()],
        }
    }

    async fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        CoreEngine::ensure_dirs();
        load_db();
        info!("♛ SimpleSMP v{} carregado (Escuro/Escarlate/Ouro/Roxo)!", env!("CARGO_PKG_VERSION"));

        context.register_permission(&Permission {
            node: OP_PERM.into(),
            description: "Detecção automática de Operadores".into(),
            default: PermissionDefault::Op(PermissionLevel::One),
            children: vec![],
        })?;

        context.register_event_handler(JoinHandler, EventPriority::Highest, true);
        context.register_event_handler(LeaveHandler, EventPriority::Normal, false);
        context.register_event_handler(MoveGuard, EventPriority::Highest, true);
        context.register_event_handler(InteractGuard, EventPriority::Highest, true);
        context.register_event_handler(BreakHandler, EventPriority::Highest, true);
        context.register_event_handler(PlaceHandler, EventPriority::Highest, true);
        context.register_event_handler(DeathHandler, EventPriority::Normal, false);
        context.register_event_handler(ChatHandler, EventPriority::Highest, true);
        context.register_event_handler(menus::MenuClickHandler, EventPriority::Normal, true);

        cmds::register_all(&context).await;

        scheduler::schedule_repeating_task(20, 20, |server| async move {
            hud::cleanup_legacy_once(&server).await;

            let mspt = server.get_mspt();
            let players = server.get_all_players();
            let max_p = server.get_max_players() as usize;
            let online = players.len();

            let mut kicks = Vec::new();
            let mut force_ops = Vec::new();
            for p in &players {
                let pname = p.get_name();
                let is_op = p.has_permission(OP_PERM.to_string()).await;
                let pos = p.get_position();
                let gm = p.get_gamemode();
                let world_name = p.get_world().get_name();

                with_state(|s| {
                    let k = pname.to_ascii_lowercase();
                    let st = s.auth.stage(&k);
                    if st != AuthStage::Authenticated {
                        if s.auth.secs_left(&k) == 0 {
                            kicks.push(pname.clone());
                        }
                    } else if is_op && !s.auth.op_verified.contains(&k) {
                        let nst = if !s.auth.trusted_ops.is_empty() && !s.auth.trusted_ops.contains(&k) {
                            s.shield.audit(&pname, "CRITICO", "ForceOP em sessão ativa! Quarentena.");
                            AuthStage::QuarantinedForceOp
                        } else {
                            s.shield.audit(&pname, "ALTO", "OP concedido em sessão ativa; exigindo /2fa.");
                            AuthStage::Need2FA
                        };
                        s.auth.sessions.insert(k.clone(), nst);
                        s.auth.joined_at.insert(k.clone(), AuthGuard::now());
                        s.auth.lock_locs.insert(
                            k.clone(),
                            SavedLoc { world: world_name, x: pos.0, y: pos.1, z: pos.2, yaw: p.get_yaw(), pitch: p.get_pitch() },
                        );
                        s.auth.saved_gms.insert(k, gm);
                        force_ops.push((pname.clone(), nst, s.auth.secs_left(&pname), s.auth.has_2fa(&pname)));
                    }
                });
            }
            for kn in kicks {
                server
                    .execute_command(format!("kick {kn} Tempo de autenticacao esgotado (90s)."), ServerSender::Console)
                    .await;
            }

            let (ev_notice, clearlag_act, should_ui, frame, tps, high_load, theme, eff_theme, font, logo, ev_banner, ev_chip, pending, should_flush, snd) =
                with_state(|s| {
                    s.perf.sample(mspt);
                    s.perf.ticks += 20;
                    let ev_n = s.events.tick();

                    let mut cl_act = 0u8;
                    if s.core.auto_clearlag_secs > 0 && online > 0 {
                        if s.core.clearlag_timer <= 1 {
                            s.core.clearlag_timer = s.core.auto_clearlag_secs;
                            cl_act = 3;
                        } else {
                            s.core.clearlag_timer -= 1;
                            if s.core.clearlag_timer == 30 { cl_act = 1; }
                            else if s.core.clearlag_timer == 10 { cl_act = 2; }
                        }
                    }

                    if s.perf.ticks.is_multiple_of(1200) {
                        let tnow = AuthGuard::now();
                        s.tpa.retain(|_, r| r.expires >= tnow);
                        s.guilds.prune();
                    }

                    let ui_due = s.perf.ticks.is_multiple_of(s.perf.tab_period_ticks);
                    let flush_due = s.perf.ticks.is_multiple_of(600);
                    let frame = if s.perf.animations { (s.perf.ticks / 20) as usize } else { 0 };
                    let eff = if s.events.is_eclipse_or_blood() {
                        PaletteTheme::ScarletEclipse
                    } else {
                        s.theme
                    };

                    let pend: Vec<_> = players
                        .iter()
                        .filter_map(|p| {
                            let st = s.auth.stage(&p.get_name());
                            if st != AuthStage::Authenticated {
                                Some((p.get_name(), st, s.auth.secs_left(&p.get_name()), s.auth.has_2fa(&p.get_name())))
                            } else {
                                None
                            }
                        })
                        .collect();

                    (
                        ev_n,
                        cl_act,
                        ui_due,
                        frame,
                        s.perf.tps(),
                        s.perf.high_load(),
                        s.theme,
                        eff,
                        s.font,
                        s.logo,
                        s.events.banner(),
                        s.events.chip(),
                        pend,
                        flush_due,
                        s.core.sound_enabled,
                    )
                });

            for (fnm, st, left, h2) in force_ops {
                if let Some(p) = server.get_player_by_name(&fnm) {
                    guard::apply_lock(&p, st, left, h2, eff_theme, font).await;
                }
            }
            if let Some(notice) = ev_notice {
                handle_event_notice(&server, notice, theme, font, snd).await;
            }
            match clearlag_act {
                1 => {
                    for pl in &players {
                        pl.show_actionbar(palette::toast(theme, font, glyph::GEAR, "ClearLag em 30s — recolha seus itens!"));
                    }
                }
                2 => {
                    for pl in &players {
                        pl.show_actionbar(palette::toast(theme, font, glyph::WARN, "ClearLag em 10s!"));
                    }
                }
                3 => {
                    server.execute_command("kill @e[type=item]".to_string(), ServerSender::Console).await;
                    for pl in &players {
                        pl.show_actionbar(palette::toast(theme, font, glyph::GEAR, "ClearLag: itens do chão limpos!"));
                    }
                }
                _ => {}
            }
            if should_flush {
                flush_db(false);
            }
            if frame.is_multiple_of(2) {
                for p in &players {
                    if let Some((_, st, left, h2)) = pending.iter().find(|(n, _, _, _)| *n == p.get_name()) {
                        guard::show_auth_title(p, *st, *left, *h2, eff_theme, font);
                    }
                }
            }
            if should_ui {
                for p in &players {
                    let pname = p.get_name();
                    let is_op = p.has_permission(OP_PERM.to_string()).await;
                    let (authed, show_hud, row, tab) = with_state(|s| {
                        let k = pname.to_ascii_lowercase();
                        let authed = s.auth.is_authed(&k);
                        let pr = s.profiles.get(&k);
                        let rank = pr.map(|x| x.rank.clone()).unwrap_or_else(|| "Viajante".into());
                        let weight = pr.map(|x| x.rank_weight).unwrap_or(100);
                        let xp = pr.map(|x| x.rank_xp).unwrap_or(0);
                        let balance = pr.map(|x| x.balance).unwrap_or(500);
                        let clan = pr.and_then(|x| x.clan.clone());
                        let vanished = pr.is_some_and(|x| x.vanished);
                        let frozen = pr.is_some_and(|x| x.frozen);
                        let afk = pr.is_some_and(|x| x.afk);
                        let show_hud = pr.map(|x| x.hud).unwrap_or(true);
                        (
                            authed,
                            show_hud,
                            HudRow {
                                rank: rank.clone(),
                                xp,
                                balance,
                                clan: clan.clone(),
                                vanished,
                                frozen,
                                op_authed: is_op && authed,
                                high_load,
                                event_chip: ev_chip.clone(),
                            },
                            TabRow {
                                rank,
                                weight,
                                clan,
                                vanished,
                                afk,
                                op_authed: is_op && authed,
                            },
                        )
                    });
                    if authed && (show_hud || row.frozen) {
                        hud::render_actionbar(p, &row, eff_theme, font);
                    }
                    hud::render_tab(
                        p,
                        &tab,
                        logo,
                        eff_theme,
                        font,
                        frame,
                        online,
                        max_p,
                        tps,
                        mspt,
                        ev_banner.as_deref(),
                    );
                }
            }
        });

        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> pumpkin_plugin_api::Result<()> {
        flush_db(true);
        info!("SimpleSMP salvo e encerrado com segurança.");
        Ok(())
    }
}

pumpkin_plugin_api::register_plugin!(SimpleSmp);
