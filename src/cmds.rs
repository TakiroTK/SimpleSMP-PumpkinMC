use pumpkin_plugin_api::{
    Context, ItemStack, Player, Server,
    command::{Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs, StringType},
    commands::CommandHandler,
    common::GameMode,
    item::ItemStackExt,
    permission::{Permission, PermissionDefault, PermissionLevel},
    server::CommandSender as ServerSender,
    text::TextComponent,
    wit::pumpkin::plugin::status_effect::{StatusEffectInstance, StatusEffectType},
};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::audio;
use crate::crypto;
use crate::engine::SaveBucket;
use crate::events::mmss;
use crate::guard::{self, Account, AuthGuard, AuthStage};
use crate::guilds::GuildRole;
use crate::hud::HeaderLogo;
use crate::menus::{self, ShopMode};
use crate::palette::{self, ARCANE_PURPLE, PaletteTheme, ROYAL_GOLD, SOFT_WHITE, TextFont, glyph};
use crate::ranks;
use crate::{OP_PERM, PLUGIN_ID, MarketListing, SavedLoc, TpaReq, flush_db, handle_event_notice, with_state};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn err(msg: &str) -> CommandError {
    CommandError::CommandFailed(TextComponent::text(msg))
}
fn req(args: &ConsumedArgs, key: &str) -> Result<String, CommandError> {
    match args.get_value(key) {
        Arg::Simple(v) => Ok(v),
        _ => Err(CommandError::InvalidConsumption(Some(key.into()))),
    }
}
fn opt(args: &ConsumedArgs, key: &str) -> Option<String> {
    match args.get_value(key) {
        Arg::Simple(v) if !v.is_empty() => Some(v),
        _ => None,
    }
}
fn hit() {
    with_state(|s| s.core.cmd_count += 1);
}
fn reply(sender: &CommandSender, theme: PaletteTheme, font: TextFont, icon: &str, msg: &str) {
    if let Some(p) = sender.as_player() {
        p.show_actionbar(palette::toast(theme, font, icon, msg));
        p.send_system_message(palette::prefix(theme, font, &format!("{icon} {msg}")), false);
    } else {
        sender.send_message(palette::prefix(theme, font, msg));
    }
}
async fn staff(sender: &CommandSender) -> Result<(), CommandError> {
    let Some(p) = sender.as_player() else { return Ok(()); };
    let name = p.get_name();
    let is_op = p.has_permission(OP_PERM.to_string()).await;
    let (st, ok) = with_state(|s| (s.auth.stage(&name), s.auth.op_verified.contains(&name.to_ascii_lowercase())));
    if st != AuthStage::Authenticated || (is_op && !ok) {
        return Err(err(if is_op { "OP: conclua /login e /2fa <pin> primeiro." } else { "Faça /login primeiro." }));
    }
    Ok(())
}
fn player_authed(sender: &CommandSender) -> Result<Player, CommandError> {
    let p = sender.as_player().ok_or_else(|| err("Apenas jogadores."))?;
    if !with_state(|s| s.auth.is_authed(&p.get_name())) {
        return Err(err("Autentique-se com /login ou /register!"));
    }
    Ok(p)
}
fn loc_of(p: &Player) -> SavedLoc {
    let pos = p.get_position();
    SavedLoc { world: p.get_world().get_name(), x: pos.0, y: pos.1, z: pos.2, yaw: p.get_yaw(), pitch: p.get_pitch() }
}
async fn tp(server: &Server, p: &Player, loc: &SavedLoc) -> Result<(), CommandError> {
    let w = server
        .get_world_by_name(&loc.world)
        .or_else(|| server.get_all_worlds().into_iter().next())
        .ok_or_else(|| err("Mundo de destino não encontrado."))?;
    p.teleport((loc.x, loc.y, loc.z), Some(loc.yaw), Some(loc.pitch), w).await;
    Ok(())
}
pub fn set_hidden(vp: Player, viewer: &Player, hide: bool) {
    if hide { viewer.hide_player(vp); } else { viewer.show_player(vp); }
}
pub async fn apply_vanish_fx(server: &Server, p: &Player) {
    p.remove_effect(StatusEffectType::Invisibility);
    p.add_effect(StatusEffectInstance {
        effect_type: StatusEffectType::Invisibility,
        duration: 2_147_483_647,
        amplifier: 1,
        ambient: false,
        show_particles: false,
        show_icon: false,
    }).await;
    server.execute_command(format!("effect give {} minecraft:invisibility 2147483647 1 true", p.get_name()), ServerSender::Console).await;
}

pub async fn deliver_kit(p: &Player, raw: &str) -> Result<String, String> {
    let kit = raw.to_ascii_lowercase();
    if !matches!(kit.as_str(), "inicial" | "starter" | "combate" | "pvp" | "minerador" | "fazendeiro") {
        return Err("Kits: inicial, combate, minerador, fazendeiro".into());
    }
    let name = p.get_name();
    let tnow = now();
    let left = with_state(|s| {
        let pr = s.profile_mut(&name);
        let cd = (pr.kit_cd.get(&kit).copied().unwrap_or(0) + 1800).saturating_sub(tnow);
        if cd == 0 {
            pr.kit_cd.insert(kit.clone(), tnow);
            s.core.mark(SaveBucket::Accounts);
        }
        cd
    });
    if left > 0 {
        return Err(format!("Aguarde {left}s para pegar o kit '{kit}'."));
    }
    let pinv = p.get_inventory();
    match kit.as_str() {
        "inicial" | "starter" => {
            pinv.give_item(ItemStack::new("minecraft:iron_sword", 1), true).await;
            pinv.give_item(ItemStack::new("minecraft:iron_pickaxe", 1), true).await;
            pinv.give_item(ItemStack::new("minecraft:cooked_beef", 32), true).await;
        }
        "combate" | "pvp" => {
            pinv.give_item(ItemStack::new("minecraft:diamond_sword", 1), true).await;
            pinv.give_item(ItemStack::new("minecraft:shield", 1), true).await;
            pinv.give_item(ItemStack::new("minecraft:golden_apple", 4), true).await;
            pinv.give_item(ItemStack::new("minecraft:arrow", 16), true).await;
        }
        "minerador" => {
            pinv.give_item(ItemStack::new("minecraft:iron_pickaxe", 1), true).await;
            pinv.give_item(ItemStack::new("minecraft:torch", 32), true).await;
            pinv.give_item(ItemStack::new("minecraft:bread", 16), true).await;
        }
        "fazendeiro" => {
            pinv.give_item(ItemStack::new("minecraft:iron_hoe", 1), true).await;
            pinv.give_item(ItemStack::new("minecraft:wheat_seeds", 32), true).await;
            pinv.give_item(ItemStack::new("minecraft:golden_carrot", 8), true).await;
            pinv.give_item(ItemStack::new("minecraft:bone_meal", 16), true).await;
        }
        _ => {}
    }
    pinv.sync();
    Ok(format!("Kit '{kit}' entregue!"))
}

pub async fn try_rankup(p: &Player, server: &Server) -> String {
    let name = p.get_name();
    let (res, theme, font, snd) = with_state(|s| {
        let out = {
            let pr = s.profile_mut(&name);
            match ranks::next_of(&pr.rank) {
                None => Err("Você já está no topo: Coroa Real!".to_string()),
                Some(next) if pr.balance < next.cost => Err(format!(
                    "Faltam Rubis p/ {}: custa ${} (saldo ${}).",
                    next.name, next.cost, pr.balance
                )),
                Some(next) => {
                    pr.balance -= next.cost;
                    pr.rank = next.name.into();
                    pr.rank_weight = next.weight;
                    pr.rank_xp = pr.rank_xp.max(next.xp_req);
                    Ok((next.name, next.cost))
                }
            }
        };
        if out.is_ok() {
            s.core.mark(SaveBucket::Ranks);
        }
        (out, s.theme, s.font, s.core.sound_enabled)
    });
    match res {
        Ok((nr, cost)) => {
            audio::play_at(server, p, "minecraft:ui.toast.challenge_complete", 0.7, 1.0, snd).await;
            let msg = format!("{name} alcançou {nr} (-${cost})!");
            for pl in server.get_all_players() {
                pl.show_actionbar(palette::toast(theme, font, glyph::CROWN, &msg));
            }
            msg
        }
        Err(e) => e,
    }
}

// ---------- Auth & Segurança ----------
struct RegisterCmd;
impl CommandHandler for RegisterCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let (pass, conf) = (req(&args, "senha")?, req(&args, "confirmar")?);
        if pass != conf { return Err(err("As senhas não coincidem!")); }
        let name = sender.get_name();
        guard::check_password(&name, &pass).map_err(|e| err(&e))?;
        if with_state(|s| s.auth.accounts.contains_key(&name.to_ascii_lowercase())) {
            return Err(err("Conta já registrada! Use /login."));
        }
        let is_op = match sender.as_player() { Some(p) => p.has_permission(OP_PERM.to_string()).await, None => false };
        let hash = crypto::hash_secret(&pass).map_err(|e| err(&e))?;
        let (st, gm, left, theme, font) = with_state(|s| {
            let k = name.to_ascii_lowercase();
            s.auth.accounts.insert(k.clone(), Account { name: name.clone(), pass_hash: hash, last_auth: AuthGuard::now(), ..Default::default() });
            let st = if is_op { AuthStage::Need2FA } else { AuthStage::Authenticated };
            s.auth.sessions.insert(k.clone(), st);
            let gm = if st == AuthStage::Authenticated {
                s.auth.lock_locs.remove(&k);
                s.auth.saved_gms.remove(&k).unwrap_or(GameMode::Survival)
            } else { GameMode::Survival };
            s.core.mark(SaveBucket::Accounts);
            (st, gm, s.auth.secs_left(&name), s.theme, s.font)
        });
        if let Some(p) = sender.as_player() {
            if st == AuthStage::Authenticated { guard::release_lock(&p, gm, theme, font, false).await; }
            else { guard::show_auth_title(&p, st, left, false, theme, font); }
        }
        reply(&sender, theme, font, glyph::SHIELD, if is_op { "OP: defina seu PIN com /2fa <pin>" } else { "Conta registrada!" });
        Ok(1)
    }
}
struct LoginCmd;
impl CommandHandler for LoginCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let pass = req(&args, "senha")?;
        let po = sender.as_player();
        let is_op = match &po { Some(p) => p.has_permission(OP_PERM.to_string()).await, None => false };
        let name = sender.get_name();
        let (res, gm, left, h2, theme, font) = with_state(|s| {
            let k = name.to_ascii_lowercase();
            let r = s.auth.verify_pass(&name, &pass, is_op);
            let gm = if matches!(r, Ok(AuthStage::Authenticated)) {
                s.auth.lock_locs.remove(&k);
                s.auth.saved_gms.remove(&k).unwrap_or(GameMode::Survival)
            } else { GameMode::Survival };
            if r.is_ok() { s.core.mark(SaveBucket::Accounts); } else { s.shield.audit(&name, "MEDIO", "Senha incorreta"); }
            (r, gm, s.auth.secs_left(&name), s.auth.has_2fa(&name), s.theme, s.font)
        });
        match res {
            Ok(AuthStage::Authenticated) => { if let Some(p) = po { guard::release_lock(&p, gm, theme, font, false).await; } reply(&sender, theme, font, glyph::CHECK, "Login confirmado!"); Ok(1) }
            Ok(AuthStage::Need2FA) => { if let Some(p) = po { guard::show_auth_title(&p, AuthStage::Need2FA, left, h2, theme, font); } reply(&sender, PaletteTheme::ScarletEclipse, font, glyph::SHIELD, if h2 { "OP: use /2fa <pin>" } else { "OP: crie /2fa <novo_pin>" }); Ok(1) }
            Err(e) => Err(err(&e)),
            _ => Ok(1),
        }
    }
}
struct TwoFaCmd;
impl CommandHandler for TwoFaCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let code = req(&args, "codigo")?;
        let (po, name) = (sender.as_player(), sender.get_name());
        let (res, gm, theme, font) = with_state(|s| {
            let k = name.to_ascii_lowercase();
            let r = s.auth.setup_or_verify_2fa(&name, &code);
            let gm = if r.is_ok() { s.auth.lock_locs.remove(&k); s.auth.saved_gms.remove(&k).unwrap_or(GameMode::Survival) } else { s.shield.audit(&name, "ALTO", "Falha 2FA"); GameMode::Survival };
            if r.is_ok() { s.core.mark(SaveBucket::Accounts); }
            (r, gm, s.theme, s.font)
        });
        match res {
            Ok(Some(rec)) => {
                if let Some(p) = po { guard::release_lock(&p, gm, theme, font, false).await; }
                sender.send_message(palette::card(theme, font, "2FA Ativado", &["✔ PIN salvo com PBKDF2!", &format!("Código recuperação (ANOTE): {rec}")]));
                Ok(1)
            }
            Ok(None) => { if let Some(p) = po { guard::release_lock(&p, gm, theme, font, false).await; } reply(&sender, theme, font, glyph::SHIELD, "2FA verificado!"); Ok(1) }
            Err(e) => Err(err(&e)),
        }
    }
}
struct TwoFaChangeCmd;
impl CommandHandler for TwoFaChangeCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (old, np) = (req(&args, "antigo")?, req(&args, "novo")?);
        guard::check_pin(&np).map_err(|e| err(&e))?;
        let nh = crypto::hash_secret(&np).map_err(|e| err(&e))?;
        let name = p.get_name();
        let (r, theme, font) = with_state(|s| {
            let r = s.auth.accounts.get_mut(&name.to_ascii_lowercase()).ok_or("Conta ausente.").and_then(|a| {
                if a.pin_hash.as_deref().is_some_and(|h| crypto::verify_secret(&old, h)) {
                    a.pin_hash = Some(nh);
                    Ok(())
                } else { Err("PIN atual inválido.") }
            });
            if r.is_ok() { s.core.mark(SaveBucket::Accounts); }
            (r, s.theme, s.font)
        });
        r.map_err(err)?;
        reply(&sender, theme, font, glyph::SHIELD, "PIN 2FA alterado!");
        Ok(1)
    }
}
struct ChangePassCmd;
impl CommandHandler for ChangePassCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (old, np, name) = (req(&args, "antiga")?, req(&args, "nova")?, p.get_name());
        guard::check_password(&name, &np).map_err(|e| err(&e))?;
        let nh = crypto::hash_secret(&np).map_err(|e| err(&e))?;
        let (r, theme, font) = with_state(|s| {
            let r = s.auth.accounts.get_mut(&name.to_ascii_lowercase()).ok_or("Conta ausente.").and_then(|a| {
                if crypto::verify_secret(&old, &a.pass_hash) { a.pass_hash = nh; Ok(()) } else { Err("Senha antiga incorreta.") }
            });
            if r.is_ok() { s.core.mark(SaveBucket::Accounts); }
            (r, s.theme, s.font)
        });
        r.map_err(err)?;
        reply(&sender, theme, font, glyph::CHECK, "Senha alterada!");
        Ok(1)
    }
}
struct AutoLoginCmd;
impl CommandHandler for AutoLoginCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (on, theme, font) = with_state(|s| {
            let on = s.auth.accounts.get_mut(&p.get_name().to_ascii_lowercase()).map(|a| { a.auto_login = !a.auto_login; a.auto_login }).unwrap_or(false);
            s.core.mark(SaveBucket::Accounts);
            (on, s.theme, s.font)
        });
        reply(&sender, theme, font, glyph::SHIELD, if on { "Auto-Login ATIVO" } else { "Auto-Login OFF" });
        Ok(1)
    }
}
struct LogoutCmd;
impl CommandHandler for LogoutCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (loc, gm, name) = (loc_of(&p), p.get_gamemode(), p.get_name());
        let (left, h2, theme, font) = with_state(|s| {
            let k = name.to_ascii_lowercase();
            s.auth.sessions.insert(k.clone(), AuthStage::NeedPassword);
            s.auth.joined_at.insert(k.clone(), AuthGuard::now());
            s.auth.op_verified.remove(&k);
            s.auth.lock_locs.insert(k.clone(), loc);
            s.auth.saved_gms.insert(k, gm);
            (s.auth.secs_left(&name), s.auth.has_2fa(&name), s.theme, s.font)
        });
        guard::apply_lock(&p, AuthStage::NeedPassword, left, h2, theme, font).await;
        Ok(1)
    }
}
struct OpGuardCmd;
impl CommandHandler for OpGuardCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        staff(&sender).await?;
        let ac = req(&args, "acao")?;
        let tgt = opt(&args, "jogador");
        let (msg, theme, font) = with_state(|s| {
            let m = match ac.to_ascii_lowercase().as_str() {
                "trust" => if let Some(t) = tgt { s.auth.trusted_ops.insert(t.to_ascii_lowercase()); s.core.mark(SaveBucket::Security); format!("{t} confiado no OpGuard!") } else { "Use /opguard trust <nick>".into() },
                "untrust" => if let Some(t) = tgt { s.auth.trusted_ops.remove(&t.to_ascii_lowercase()); s.core.mark(SaveBucket::Security); format!("{t} removido.") } else { "Use /opguard untrust <nick>".into() },
                _ => if s.auth.trusted_ops.is_empty() { "OpGuard aberto (todo OP exige /2fa)".into() } else { format!("OPs: {}", s.auth.trusted_ops.iter().cloned().collect::<Vec<_>>().join(", ")) },
            };
            (m, s.theme, s.font)
        });
        reply(&sender, theme, font, glyph::SHIELD, &msg);
        Ok(1)
    }
}
struct SecLogCmd;
impl CommandHandler for SecLogCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        staff(&sender).await?;
        let (logs, theme, font) = with_state(|s| (s.shield.recent(6), s.theme, s.font));
        if logs.is_empty() { reply(&sender, theme, font, glyph::SHIELD, "Sem incidentes!"); }
        else {
            let lines: Vec<String> = logs.into_iter().map(|e| format!("[{}] {}: {}", e.level, e.actor, e.detail)).collect();
            let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
            sender.send_message(palette::card(theme, font, "Auditoria", &refs));
        }
        Ok(1)
    }
}
struct PassCodeCmd;
impl CommandHandler for PassCodeCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        staff(&sender).await?;
        let label = req(&args, "etiqueta")?;
        let (code, theme, font) = with_state(|s| (crypto::event_pass(&s.pass_secret, &label), s.theme, s.font));
        sender.send_message(palette::card(theme, font, "Passe HMAC", &[&format!("Convidado: {label}"), &format!("Código: {code}")]));
        Ok(1)
    }
}

// ---------- Menus & Eventos ----------
struct MenuCmd;
impl CommandHandler for MenuCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (t, f) = with_state(|s| (s.theme, s.font));
        menus::open_hub(&p, t, f).await;
        Ok(1)
    }
}
struct AdminCmd;
impl CommandHandler for AdminCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        staff(&sender).await?;
        let p = player_authed(&sender)?;
        let (t, f) = with_state(|s| (s.theme, s.font));
        menus::open_admin(&p, t, f).await;
        Ok(1)
    }
}
struct KitsCmd;
impl CommandHandler for KitsCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        if let Some(k) = opt(&args, "nome") {
            let (t, f) = with_state(|s| (s.theme, s.font));
            let msg = deliver_kit(&p, &k).await.map_err(|e| err(&e))?;
            reply(&sender, t, f, glyph::CHECK, &msg);
        } else {
            let (t, f) = with_state(|s| (s.theme, s.font));
            menus::open_kits(&p, t, f).await;
        }
        Ok(1)
    }
}
struct EventCmd;
impl CommandHandler for EventCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let ac = opt(&args, "acao").unwrap_or_else(|| "status".into()).to_ascii_lowercase();
        let a1 = opt(&args, "arg1");
        let a2 = opt(&args, "arg2");
        let (theme, font, snd) = with_state(|s| (s.theme, s.font, s.core.sound_enabled));

        match ac.as_str() {
            "setlocal" => {
                staff(&sender).await?;
                let p = player_authed(&sender)?;
                let l = loc_of(&p);
                with_state(|s| { s.event_spawn = Some(l); s.core.mark(SaveBucket::Locations); });
                reply(&sender, theme, font, glyph::CHECK, "Local do evento definido!");
            }
            "entrar" | "join" => {
                let p = player_authed(&sender)?;
                let dest = with_state(|s| s.event_spawn.clone().or_else(|| s.spawn.clone())).ok_or_else(|| err("Local do evento não definido."))?;
                tp(&server, &p, &dest).await?;
                reply(&sender, theme, font, glyph::STAR, "Você entrou no evento!");
            }
            "iniciar" | "start" => {
                staff(&sender).await?;
                let preset = a1.unwrap_or_else(|| "eclipse".into());
                let secs = a2.and_then(|v| v.parse::<u64>().ok());
                let ev = with_state(|s| s.events.start(&preset, secs));
                let eff = if matches!(ev.kind, crate::events::EventKind::Eclipse | crate::events::EventKind::Bloodmoon) {
                    PaletteTheme::ScarletEclipse
                } else { theme };
                audio::broadcast(&server, "minecraft:event.raid.horn", 0.65, 1.0, snd).await;
                let sub = format!("{} • {} • {}x XP/Rubis", ev.phase.label(), mmss(ev.secs_left), ev.multiplier);
                for pl in server.get_all_players() {
                    pl.send_title_animation(10, 65, 15);
                    pl.show_title(palette::gradient(&ev.name, eff, font, true));
                    pl.show_subtitle(palette::txt(&sub, ROYAL_GOLD, true));
                }
            }
            "parar" | "stop" => {
                staff(&sender).await?;
                let n = with_state(|s| s.events.stop()).ok_or_else(|| err("Nenhum evento ativo."))?;
                for pl in server.get_all_players() {
                    pl.show_actionbar(palette::toast(theme, font, glyph::STAR, &format!("{n} encerrado!")));
                }
            }
            "avancar" | "fase" => {
                staff(&sender).await?;
                let n = with_state(|s| s.events.advance()).ok_or_else(|| err("Nenhum evento ativo."))?;
                handle_event_notice(&server, n, theme, font, snd).await;
            }
            "premio" => {
                staff(&sender).await?;
                let (Some(tgt), Some(val)) = (a1, a2) else { return Err(err("Use /evento premio <nick> <rubis>")); };
                let amt: u64 = val.parse().map_err(|_| err("Valor inválido."))?;
                let ok = with_state(|s| {
                    if let Some(pr) = s.profiles.get_mut(&tgt.to_ascii_lowercase()) {
                        pr.balance = pr.balance.saturating_add(amt);
                        s.core.mark(SaveBucket::Economy);
                        true
                    } else { false }
                });
                if !ok { return Err(err("Jogador não encontrado.")); }
                audio::broadcast(&server, "minecraft:ui.toast.challenge_complete", 0.7, 1.0, snd).await;
                for pl in server.get_all_players() {
                    pl.send_title_animation(10, 65, 15);
                    pl.show_title(palette::gradient("♛ VENCEDOR ♛", PaletteTheme::GildedShadow, font, true));
                    pl.show_subtitle(palette::txt(&format!("{tgt} ganhou +${amt} Rubis!"), ROYAL_GOLD, true));
                }
            }
            _ => {
                let info = with_state(|s| s.events.banner());
                match info {
                    Some(line) => sender.send_message(palette::card(theme, font, "Evento Atual", &[&line, "Presets: eclipse, lua, guerra, mineracao, colheita, torneio"])),
                    None => reply(&sender, theme, font, glyph::DIAMOND, "Sem evento. Presets: eclipse, lua, guerra, mineracao, colheita, torneio"),
                }
            }
        }
        Ok(1)
    }
}

// ---------- Clãs ----------
struct ClanHelpCmd;
impl CommandHandler for ClanHelpCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (theme, font, info) = with_state(|s| {
            let i = s.guilds.of(&p.get_name()).map(|g| format!("[{}] {} • {}m • Banco ${} • {}pts", g.tag, g.name, g.members.len(), g.bank, g.points));
            (s.theme, s.font, i)
        });
        sender.send_message(palette::card(theme, font, "Clãs SimpleSMP", &[
            &info.unwrap_or_else(|| "Você não está em um clã.".into()),
            "/clan criar <TAG> <Nome> ($1000) | /clan desfazer",
            "/clan convidar <nick> | /clan aceitar <TAG> | /clan sair",
            "/clan expulsar <nick> | /clan promover <nick> | /clan top",
            "/clan setbase | /clan base | /clan banco <dep|sacar> <valor>",
            "/clan aliado <TAG> | /clan guerra <TAG> | /c <msg>",
        ]));
        Ok(1)
    }
}
struct ClanCreateCmd;
impl CommandHandler for ClanCreateCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (tag, name, pn) = (req(&args, "tag")?, req(&args, "nome")?, p.get_name());
        let (r, theme, font, snd) = with_state(|s| {
            if s.profile_mut(&pn).balance < 1000 { return (Err("Criar clã custa $1000 Rubis!".into()), s.theme, s.font, s.core.sound_enabled); }
            let r = s.guilds.create(&pn, &tag, &name);
            if let Ok(ref ct) = r {
                { let pr = s.profile_mut(&pn); pr.balance -= 1000; pr.clan = Some(ct.clone()); }
                s.core.mark(SaveBucket::Guilds);
                s.core.mark(SaveBucket::Economy);
            }
            (r, s.theme, s.font, s.core.sound_enabled)
        });
        let ct = r.map_err(|e| err(&e))?;
        audio::play_at(&server, &p, "minecraft:ui.toast.challenge_complete", 0.65, 1.1, snd).await;
        for pl in server.get_all_players() {
            pl.show_actionbar(palette::toast(theme, font, glyph::SWORD, &format!("{pn} fundou o clã [{ct}] {name}!")));
        }
        Ok(1)
    }
}
struct ClanSub1Cmd;
impl CommandHandler for ClanSub1Cmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (sub, pn) = (req(&args, "sub")?, p.get_name());
        match sub.to_ascii_lowercase().as_str() {
            "sair" => {
                let (r, t, f) = with_state(|s| {
                    let r = s.guilds.leave(&pn);
                    if r.is_ok() { s.profile_mut(&pn).clan = None; s.core.mark(SaveBucket::Guilds); }
                    (r, s.theme, s.font)
                });
                let (tag, gone) = r.map_err(|e| err(&e))?;
                reply(&sender, t, f, glyph::SWORD, &if gone { format!("Clã [{tag}] dissolvido.") } else { format!("Você saiu de [{tag}].") });
            }
            "desfazer" => {
                let (r, t, f) = with_state(|s| {
                    let r = s.guilds.disband(&pn);
                    if let Ok((_, ref mems)) = r {
                        for m in mems { if let Some(pr) = s.profiles.get_mut(m) { pr.clan = None; } }
                        s.core.mark(SaveBucket::Guilds);
                    }
                    (r, s.theme, s.font)
                });
                let (tag, _) = r.map_err(|e| err(&e))?;
                reply(&sender, t, f, glyph::CROSS, &format!("Clã [{tag}] desfeito."));
            }
            "setbase" => {
                let l = loc_of(&p);
                let (r, t, f) = with_state(|s| {
                    let pk = pn.to_ascii_lowercase();
                    let r = s.guilds.of_mut(&pn).ok_or("Sem clã.").and_then(|g| {
                        if g.members.get(&pk) == Some(&GuildRole::Member) { Err("Só Líder/Oficial.") }
                        else { g.base = Some(l); Ok(g.tag.clone()) }
                    });
                    if r.is_ok() { s.core.mark(SaveBucket::Guilds); }
                    (r, s.theme, s.font)
                });
                reply(&sender, t, f, glyph::CHECK, &format!("Base [{}] definida!", r.map_err(err)?));
            }
            "base" => {
                let (opt_l, t, f) = with_state(|s| (s.guilds.of(&pn).and_then(|g| g.base.clone()), s.theme, s.font));
                let loc = opt_l.ok_or_else(|| err("Clã sem base definida."))?;
                let back = loc_of(&p);
                with_state(|s| s.profile_mut(&pn).last_loc = Some(back));
                tp(&server, &p, &loc).await?;
                reply(&sender, t, f, glyph::SWORD, "Base do clã!");
            }
            "top" | "listar" => {
                let (lines, t, f) = with_state(|s| {
                    let l = s.guilds.top(6).into_iter().enumerate().map(|(i, g)| format!("#{} [{}] ${} • {}m • {}pts", i + 1, g.tag, g.bank, g.members.len(), g.points)).collect::<Vec<_>>();
                    (l, s.theme, s.font)
                });
                if lines.is_empty() { reply(&sender, t, f, glyph::SWORD, "Nenhum clã criado ainda."); }
                else {
                    let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                    sender.send_message(palette::card(t, f, "Top Clãs", &refs));
                }
            }
            _ => return Err(err("Use /clan para ver os subcomandos.")),
        }
        Ok(1)
    }
}
struct ClanSub2Cmd;
impl CommandHandler for ClanSub2Cmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (sub, a2, pn) = (req(&args, "sub")?, req(&args, "arg")?, p.get_name());
        match sub.to_ascii_lowercase().as_str() {
            "convidar" => {
                let target = server.get_player_by_name(&a2).ok_or_else(|| err("Jogador offline."))?;
                let tn = target.get_name();
                let (r, t, f) = with_state(|s| (s.guilds.invite(&pn, &tn), s.theme, s.font));
                let tag = r.map_err(|e| err(&e))?;
                target.send_system_message(palette::prefix(t, f, &format!("{pn} convidou você p/ [{tag}]! Use /clan aceitar {tag}")), false);
                reply(&sender, t, f, glyph::CHECK, &format!("Convite enviado para {tn}!"));
            }
            "aceitar" | "entrar" => {
                let (r, t, f) = with_state(|s| {
                    let r = s.guilds.accept(&pn, &a2);
                    if let Ok(ref tag) = r { s.profile_mut(&pn).clan = Some(tag.clone()); s.core.mark(SaveBucket::Guilds); }
                    (r, s.theme, s.font)
                });
                reply(&sender, t, f, glyph::SWORD, &format!("Entrou no clã [{}]!", r.map_err(|e| err(&e))?));
            }
            "expulsar" => {
                let tk = a2.to_ascii_lowercase();
                let (r, t, f) = with_state(|s| {
                    let pk = pn.to_ascii_lowercase();
                    let r = s.guilds.of_mut(&pn).ok_or("Sem clã.").and_then(|g| {
                        if g.members.get(&pk) == Some(&GuildRole::Member) { Err("Sem permissão.") }
                        else if g.members.get(&tk) == Some(&GuildRole::Leader) { Err("Não pode expulsar o Líder!") }
                        else if g.members.remove(&tk).is_some() { Ok(()) } else { Err("Não está no clã.") }
                    });
                    if r.is_ok() {
                        s.guilds.member_of.remove(&tk);
                        if let Some(pr) = s.profiles.get_mut(&tk) { pr.clan = None; }
                        s.core.mark(SaveBucket::Guilds);
                    }
                    (r, s.theme, s.font)
                });
                r.map_err(err)?;
                reply(&sender, t, f, glyph::WARN, &format!("{a2} expulso do clã."));
            }
            "promover" => {
                let tk = a2.to_ascii_lowercase();
                let (r, t, f) = with_state(|s| {
                    let pk = pn.to_ascii_lowercase();
                    let r = s.guilds.of_mut(&pn).ok_or("Sem clã.").and_then(|g| {
                        if g.members.get(&pk) != Some(&GuildRole::Leader) { Err("Apenas o Líder.") }
                        else if let Some(role) = g.members.get_mut(&tk) { *role = GuildRole::Officer; Ok(()) } else { Err("Não é membro.") }
                    });
                    if r.is_ok() { s.core.mark(SaveBucket::Guilds); }
                    (r, s.theme, s.font)
                });
                r.map_err(err)?;
                reply(&sender, t, f, glyph::CROWN, &format!("{a2} promovido a Oficial!"));
            }
            "aliado" | "guerra" => {
                let (ally, tt) = (sub.eq_ignore_ascii_case("aliado"), a2.to_ascii_uppercase());
                let (r, t, f) = with_state(|s| {
                    let pk = pn.to_ascii_lowercase();
                    let r = s.guilds.of_mut(&pn).ok_or("Sem clã.").and_then(|g| {
                        if g.members.get(&pk) == Some(&GuildRole::Member) { Err("Sem permissão.") }
                        else if ally { g.rivals.remove(&tt); g.allies.insert(tt.clone()); Ok(format!("Aliado: [{tt}]")) }
                        else { g.allies.remove(&tt); g.rivals.insert(tt.clone()); Ok(format!("Guerra: [{tt}]")) }
                    });
                    if r.is_ok() { s.core.mark(SaveBucket::Guilds); }
                    (r, s.theme, s.font)
                });
                reply(&sender, t, f, glyph::SWORD, &r.map_err(err)?);
            }
            _ => return Err(err("Use /clan para ver ajuda.")),
        }
        Ok(1)
    }
}
struct ClanBankCmd;
impl CommandHandler for ClanBankCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (op, pn) = (req(&args, "op")?, p.get_name());
        let amt: u64 = req(&args, "valor")?.parse().map_err(|_| err("Valor inválido."))?;
        if amt == 0 { return Err(err("Valor deve ser maior que zero.")); }
        let (r, t, f) = with_state(|s| {
            let r = match op.to_ascii_lowercase().as_str() {
                "depositar" | "dep" => {
                    if s.profile_mut(&pn).balance < amt { Err("Saldo insuficiente.") }
                    else if let Some(g) = s.guilds.of_mut(&pn) {
                        g.bank = g.bank.saturating_add(amt);
                        let b = g.bank;
                        s.profile_mut(&pn).balance -= amt;
                        s.core.mark(SaveBucket::Guilds);
                        s.core.mark(SaveBucket::Economy);
                        Ok(format!("+${amt} • Banco: ${b}"))
                    } else { Err("Sem clã.") }
                }
                "sacar" => {
                    let pk = pn.to_ascii_lowercase();
                    let out = s.guilds.of_mut(&pn).ok_or("Sem clã.").and_then(|g| {
                        if g.members.get(&pk) == Some(&GuildRole::Member) { Err("Sem permissão.") }
                        else if g.bank < amt { Err("Saldo insuficiente no banco.") }
                        else { g.bank -= amt; Ok(g.bank) }
                    });
                    out.map(|b| {
                        s.profile_mut(&pn).balance = s.profile_mut(&pn).balance.saturating_add(amt);
                        s.core.mark(SaveBucket::Guilds);
                        s.core.mark(SaveBucket::Economy);
                        format!("-${amt} • Banco: ${b}")
                    })
                }
                _ => Err("Use depositar ou sacar."),
            };
            (r, s.theme, s.font)
        });
        reply(&sender, t, f, glyph::STAR, &r.map_err(err)?);
        Ok(1)
    }
}
struct ClanChatCmd;
impl CommandHandler for ClanChatCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (msg, pn) = (req(&args, "mensagem")?, p.get_name());
        let (info, font) = with_state(|s| {
            (s.guilds.of(&pn).map(|g| (g.tag.clone(), g.members.keys().cloned().collect::<Vec<_>>())), s.font)
        });
        let (tag, mems) = info.ok_or_else(|| err("Sem clã."))?;
        for pl in server.get_all_players() {
            if mems.contains(&pl.get_name().to_ascii_lowercase()) {
                let line = TextComponent::text("")
                    .add_child(palette::clan_tag(&tag, font))
                    .add_child(palette::txt(&format!(" {pn} {} ", glyph::ARROW), ARCANE_PURPLE, true))
                    .add_child(palette::txt(&msg, SOFT_WHITE, false));
                pl.send_system_message(line, false);
            }
        }
        Ok(1)
    }
}

// ---------- Staff ----------
fn parse_gm(raw: &str) -> Option<(GameMode, &'static str)> {
    match raw.to_ascii_lowercase().as_str() {
        "0" | "s" | "survival" => Some((GameMode::Survival, "Survival")),
        "1" | "c" | "creative" => Some((GameMode::Creative, "Criativo")),
        "2" | "a" | "adventure" => Some((GameMode::Adventure, "Aventura")),
        "3" | "sp" | "spectator" => Some((GameMode::Spectator, "Espectador")),
        _ => None,
    }
}
struct GmCmd;
impl CommandHandler for GmCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let (gm, lbl) = parse_gm(&req(&args, "modo")?).ok_or_else(|| err("Use /gm <0|1|2|3|s|c|a|sp> [nick]"))?;
        let t = match opt(&args, "jogador") { Some(n) => server.get_player_by_name(&n).ok_or_else(|| err("Offline."))?, None => player_authed(&sender)? };
        t.set_gamemode(gm).await;
        let (th, f) = with_state(|s| (s.theme, s.font));
        t.show_actionbar(palette::toast(th, f, glyph::GEAR, &format!("Modo: {lbl}")));
        reply(&sender, th, f, glyph::GEAR, &format!("{} -> {lbl}", t.get_name()));
        Ok(1)
    }
}
struct VanishCmd;
impl CommandHandler for VanishCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let p = player_authed(&sender)?; let pn = p.get_name();
        let (van, t, f) = with_state(|s| { let pr = s.profile_mut(&pn); pr.vanished = !pr.vanished; (pr.vanished, s.theme, s.font) });
        p.set_tab_list_listed(!van); p.set_sleeping_ignored(van);
        if van { apply_vanish_fx(&server, &p).await; }
        else { p.remove_effect(StatusEffectType::Invisibility); server.execute_command(format!("effect clear {pn} minecraft:invisibility"), ServerSender::Console).await; }
        for v in server.get_all_players() {
            if v.get_name() != pn && let Some(vp) = server.get_player_by_name(&pn) { set_hidden(vp, &v, van); }
        }
        reply(&sender, t, f, glyph::GHOST, if van { "Vanish ON" } else { "Vanish OFF" });
        Ok(1)
    }
}
struct InvseeCmd;
impl CommandHandler for InvseeCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let st = player_authed(&sender)?;
        let tgt = server.get_player_by_name(&req(&args, "jogador")?).ok_or_else(|| err("Offline."))?;
        let (t, f) = with_state(|s| (s.theme, s.font));
        menus::open_invsee(&st, &tgt, t, f).await;
        Ok(1)
    }
}
struct EnderSeeCmd;
impl CommandHandler for EnderSeeCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let st = player_authed(&sender)?;
        let tgt = opt(&args, "jogador").unwrap_or_else(|| st.get_name());
        let (t, f) = with_state(|s| (s.theme, s.font));
        menus::open_vault(&st, &tgt, t, f).await;
        Ok(1)
    }
}
struct EcCmd;
impl CommandHandler for EcCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let (t, f) = with_state(|s| (s.theme, s.font));
        let owner = p.get_name();
        menus::open_vault(&p, &owner, t, f).await;
        Ok(1)
    }
}
struct TpCmd;
impl CommandHandler for TpCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?;
        let tg = server.get_player_by_name(&req(&args, "jogador")?).ok_or_else(|| err("Offline."))?;
        let (b, d, tn) = (loc_of(&p), loc_of(&tg), tg.get_name());
        let (t, f) = with_state(|s| { s.profile_mut(&p.get_name()).last_loc = Some(b); (s.theme, s.font) });
        tp(&server, &p, &d).await?; reply(&sender, t, f, glyph::BOLT, &format!("TP -> {tn}")); Ok(1)
    }
}
struct TpHereCmd;
impl CommandHandler for TpHereCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?;
        let tg = server.get_player_by_name(&req(&args, "jogador")?).ok_or_else(|| err("Offline."))?;
        let (d, b, tn) = (loc_of(&p), loc_of(&tg), tg.get_name());
        let (t, f) = with_state(|s| { s.profile_mut(&tn).last_loc = Some(b); (s.theme, s.font) });
        tp(&server, &tg, &d).await?; reply(&sender, t, f, glyph::BOLT, &format!("Puxou {tn}")); Ok(1)
    }
}
struct TpAllCmd;
impl CommandHandler for TpAllCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?;
        let (pn, d) = (p.get_name(), loc_of(&p));
        let (t, f) = with_state(|s| (s.theme, s.font));
        let mut n = 0;
        for pl in server.get_all_players() {
            if pl.get_name() != pn && with_state(|s| s.auth.is_authed(&pl.get_name())) { let _ = tp(&server, &pl, &d).await; n += 1; }
        }
        reply(&sender, t, f, glyph::BOLT, &format!("TPAll: {n} jogadores")); Ok(1)
    }
}
struct HealCmd;
impl CommandHandler for HealCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let tg = match opt(&args, "jogador") { Some(n) => server.get_player_by_name(&n).ok_or_else(|| err("Offline."))?, None => player_authed(&sender)? };
        tg.set_health(tg.get_max_health()); tg.set_food_level(20); tg.set_saturation(20.0); tg.clear_effects();
        let (van, t, f) = with_state(|s| (s.profile_mut(&tg.get_name()).vanished, s.theme, s.font));
        if van { apply_vanish_fx(&server, &tg).await; }
        tg.show_actionbar(palette::toast(t, f, glyph::CHECK, "Curado!")); Ok(1)
    }
}
struct FeedCmd;
impl CommandHandler for FeedCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let tg = match opt(&args, "jogador") { Some(n) => server.get_player_by_name(&n).ok_or_else(|| err("Offline."))?, None => player_authed(&sender)? };
        tg.set_food_level(20); tg.set_saturation(20.0);
        let (t, f) = with_state(|s| (s.theme, s.font));
        tg.show_actionbar(palette::toast(t, f, glyph::CHECK, "Alimentado!")); Ok(1)
    }
}
struct FreezeCmd { on: bool }
impl CommandHandler for FreezeCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let tg = server.get_player_by_name(&req(&args, "jogador")?).ok_or_else(|| err("Offline."))?;
        let (tn, l) = (tg.get_name(), loc_of(&tg));
        let (t, f) = with_state(|s| {
            s.profile_mut(&tn).frozen = self.on;
            if self.on { s.auth.lock_locs.insert(tn.to_ascii_lowercase(), l); } else { s.auth.lock_locs.remove(&tn.to_ascii_lowercase()); }
            (s.theme, s.font)
        });
        tg.set_movement_locked(self.on);
        if self.on {
            tg.send_title_animation(5, 120, 10);
            tg.show_title(palette::txt("❄ CONGELADO ❄", palette::Rgb::new(110, 190, 255), true));
            tg.show_subtitle(palette::txt("Não deslogue! Aguarde a Staff.", palette::SCARLET, true));
        } else {
            tg.show_actionbar(palette::toast(t, f, glyph::CHECK, "Você foi descongelado!"));
        }
        reply(&sender, t, f, glyph::SNOW, &format!("{tn}: {}", if self.on { "congelado" } else { "livre" }));
        Ok(1)
    }
}
struct KickCmd;
impl CommandHandler for KickCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let tn = req(&args, "jogador")?; let rs = opt(&args, "motivo").unwrap_or_else(|| "Expulso pela Staff".into());
        server.execute_command(format!("kick {tn} {rs}"), ServerSender::Console).await;
        let (t, f) = with_state(|s| { s.shield.audit(sender.get_name(), "INFO", format!("Kick {tn}: {rs}")); (s.theme, s.font) });
        reply(&sender, t, f, glyph::WARN, &format!("Kick: {tn}")); Ok(1)
    }
}
struct BanCmd;
impl CommandHandler for BanCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let tn = req(&args, "jogador")?; let rs = opt(&args, "motivo").unwrap_or_else(|| "Banido pela Staff".into());
        server.execute_command(format!("ban {tn} {rs}"), ServerSender::Console).await;
        let (t, f) = with_state(|s| { s.shield.audit(sender.get_name(), "ALTO", format!("Ban {tn}: {rs}")); (s.theme, s.font) });
        reply(&sender, t, f, glyph::LOCK, &format!("Ban: {tn}")); Ok(1)
    }
}
struct UnbanCmd;
impl CommandHandler for UnbanCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let tn = req(&args, "jogador")?;
        server.execute_command(format!("pardon {tn}"), ServerSender::Console).await;
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::CHECK, &format!("Unban: {tn}")); Ok(1)
    }
}
struct MuteCmd { on: bool }
impl CommandHandler for MuteCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let tn = req(&args, "jogador")?;
        let (t, f) = with_state(|s| { s.profile_mut(&tn).muted = self.on; s.core.mark(SaveBucket::Accounts); (s.theme, s.font) });
        reply(&sender, t, f, glyph::WARN, &format!("{tn} {}", if self.on { "silenciado" } else { "livre" })); Ok(1)
    }
}
struct ScCmd;
impl CommandHandler for ScCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let (msg, sn) = (req(&args, "mensagem")?, sender.get_name());
        for p in server.get_all_players() {
            if p.has_permission(OP_PERM.to_string()).await && with_state(|s| s.auth.is_authed(&p.get_name())) {
                let line = TextComponent::text("")
                    .add_child(palette::txt("[🛡 STAFF] ", palette::SCARLET, true))
                    .add_child(palette::txt(&format!("{sn}: "), ROYAL_GOLD, true))
                    .add_child(palette::txt(&msg, SOFT_WHITE, false));
                p.send_system_message(line, false);
            }
        }
        Ok(1)
    }
}
struct SpyCmd;
impl CommandHandler for SpyCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?;
        let (on, t, f) = with_state(|s| { let pr = s.profile_mut(&p.get_name()); pr.spy = !pr.spy; (pr.spy, s.theme, s.font) });
        reply(&sender, t, f, glyph::SHIELD, if on { "Spy ON" } else { "Spy OFF" }); Ok(1)
    }
}
struct BcCmd;
impl CommandHandler for BcCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let msg = req(&args, "mensagem")?;
        let (t, f, snd) = with_state(|s| (s.theme, s.font, s.core.sound_enabled));
        audio::broadcast(&server, "minecraft:block.note_block.chime", 0.6, 1.2, snd).await;
        for p in server.get_all_players() { p.send_system_message(palette::card(t, f, "AVISO OFICIAL", &[&msg]), false); }
        Ok(1)
    }
}
struct ClearLagCmd;
impl CommandHandler for ClearLagCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        server.execute_command("kill @e[type=item]".to_string(), ServerSender::Console).await;
        let (t, f) = with_state(|s| (s.theme, s.font));
        for p in server.get_all_players() { p.show_actionbar(palette::toast(t, f, glyph::GEAR, "ClearLag executado!")); }
        Ok(1)
    }
}
struct LockChatCmd;
impl CommandHandler for LockChatCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let (on, t, f) = with_state(|s| { s.core.chat_locked = !s.core.chat_locked; (s.core.chat_locked, s.theme, s.font) });
        for p in server.get_all_players() { p.show_actionbar(palette::toast(t, f, glyph::LOCK, if on { "Chat TRAVADO" } else { "Chat ABERTO" })); }
        Ok(1)
    }
}
struct ClearChatCmd;
impl CommandHandler for ClearChatCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let (t, f) = with_state(|s| (s.theme, s.font)); let sp = "\n".repeat(40);
        for p in server.get_all_players() {
            if !p.has_permission(OP_PERM.to_string()).await { p.send_system_message(TextComponent::text(&sp), false); }
            p.show_actionbar(palette::toast(t, f, glyph::STAR, "Chat limpo!"));
        }
        Ok(1)
    }
}

struct TimeCmd;
impl CommandHandler for TimeCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let action = req(&args, "acao")?.to_ascii_lowercase();
        let command = match action.as_str() {
            "dia" | "day" => "time set day",
            "noite" | "night" => "time set night",
            "amanhecer" | "dawn" => "time set 1000",
            "meia_noite" | "midnight" => "time set 18000",
            _ => return Err(err("Use: /tempo dia|noite|amanhecer|meia_noite")),
        };
        server.execute_command(command.to_string(), ServerSender::Console).await;
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::STAR, &format!("Tempo: {action}"));
        Ok(1)
    }
}

struct WeatherCmd;
impl CommandHandler for WeatherCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let action = req(&args, "acao")?.to_ascii_lowercase();
        let command = match action.as_str() {
            "limpo" | "clear" | "sol" => "weather clear",
            "chuva" | "rain" => "weather rain",
            "tempestade" | "thunder" => "weather thunder",
            _ => return Err(err("Use: /clima limpo|chuva|tempestade")),
        };
        server.execute_command(command.to_string(), ServerSender::Console).await;
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::GEAR, &format!("Clima: {action}"));
        Ok(1)
    }
}

struct SuicideCmd;
impl CommandHandler for SuicideCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        server.execute_command(format!("kill {}", p.get_name()), ServerSender::Console).await;
        Ok(1)
    }
}
struct SlowChatCmd;
impl CommandHandler for SlowChatCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let sec: u64 = req(&args, "segundos")?.parse().map_err(|_| err("Número inválido."))?;
        let (t, f) = with_state(|s| { s.core.slowchat_secs = sec; (s.theme, s.font) });
        reply(&sender, t, f, glyph::GEAR, &format!("SlowChat: {sec}s")); Ok(1)
    }
}
struct MaintCmd;
impl CommandHandler for MaintCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let (on, t, f) = with_state(|s| { s.core.maintenance = !s.core.maintenance; (s.core.maintenance, s.theme, s.font) });
        reply(&sender, t, f, glyph::WARN, if on { "Manutenção ON" } else { "Manutenção OFF" }); Ok(1)
    }
}
struct SaveCmd;
impl CommandHandler for SaveCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; flush_db(true);
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::CHECK, "Banco salvo em disco!"); Ok(1)
    }
}
struct SoundCmd;
impl CommandHandler for SoundCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let (on, t, f) = with_state(|s| { s.core.sound_enabled = !s.core.sound_enabled; (s.core.sound_enabled, s.theme, s.font) });
        reply(&sender, t, f, glyph::GEAR, if on { "Sons de Evento ON" } else { "Sons de Evento OFF" }); Ok(1)
    }
}

// ---------- Teleporte, Social & Economia ----------
struct SetSpawnCmd;
impl CommandHandler for SetSpawnCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?; let l = loc_of(&p);
        let (t, f) = with_state(|s| { s.spawn = Some(l); s.core.mark(SaveBucket::Locations); (s.theme, s.font) });
        reply(&sender, t, f, glyph::CROWN, "Spawn salvo!"); Ok(1)
    }
}
struct SpawnCmd;
impl CommandHandler for SpawnCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let back = loc_of(&p);
        let (loc, t, f) = with_state(|s| { s.profile_mut(&p.get_name()).last_loc = Some(back); (s.spawn.clone(), s.theme, s.font) });
        tp(&server, &p, &loc.ok_or_else(|| err("Spawn não definido."))?).await?;
        reply(&sender, t, f, glyph::STAR, "Spawn!"); Ok(1)
    }
}
struct SetHomeCmd;
impl CommandHandler for SetHomeCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let hn = opt(&args, "nome").unwrap_or_else(|| "principal".into()).to_ascii_lowercase();
        let l = loc_of(&p);
        let (r, t, f) = with_state(|s| {
            let r = {
                let pr = s.profile_mut(&p.get_name());
                let max = ranks::spec_of(&pr.rank).max_homes;
                if !pr.homes.contains_key(&hn) && pr.homes.len() >= max { Err(format!("Limite: {max} homes!")) }
                else { pr.homes.insert(hn.clone(), l); Ok(()) }
            };
            if r.is_ok() { s.core.mark(SaveBucket::Accounts); }
            (r, s.theme, s.font)
        });
        r.map_err(|e| err(&e))?; reply(&sender, t, f, glyph::CHECK, &format!("Home '{hn}' salva!")); Ok(1)
    }
}
struct HomeCmd;
impl CommandHandler for HomeCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let hn = opt(&args, "nome").unwrap_or_else(|| "principal".into()).to_ascii_lowercase();
        let back = loc_of(&p);
        let (loc, t, f) = with_state(|s| { let pr = s.profile_mut(&p.get_name()); pr.last_loc = Some(back); (pr.homes.get(&hn).cloned(), s.theme, s.font) });
        tp(&server, &p, &loc.ok_or_else(|| err("Home inexistente."))?).await?;
        reply(&sender, t, f, glyph::STAR, &format!("Home '{hn}'")); Ok(1)
    }
}
struct DelHomeCmd;
impl CommandHandler for DelHomeCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let k = req(&args, "nome")?.to_ascii_lowercase();
        let (ok, t, f) = with_state(|s| { let ok = s.profile_mut(&p.get_name()).homes.remove(&k).is_some(); if ok { s.core.mark(SaveBucket::Accounts); } (ok, s.theme, s.font) });
        if !ok { return Err(err("Home não encontrada.")); }
        reply(&sender, t, f, glyph::CROSS, &format!("Home '{k}' removida")); Ok(1)
    }
}
struct HomesCmd;
impl CommandHandler for HomesCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (list, max, t, f) = with_state(|s| {
            let pr = s.profiles.get(&p.get_name().to_ascii_lowercase());
            let names = pr.map(|x| x.homes.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
            let max = pr.map(|x| ranks::spec_of(&x.rank).max_homes).unwrap_or(2);
            (names, max, s.theme, s.font)
        });
        let j = if list.is_empty() { "Nenhuma".into() } else { list.join(", ") };
        sender.send_message(palette::card(t, f, "Suas Homes", &[&format!("({}/{max}): {j}", list.len())])); Ok(1)
    }
}
struct SetWarpCmd;
impl CommandHandler for SetWarpCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?;
        let k = req(&args, "nome")?.to_ascii_lowercase(); let l = loc_of(&p);
        let (t, f) = with_state(|s| { s.warps.insert(k.clone(), l); s.core.mark(SaveBucket::Locations); (s.theme, s.font) });
        reply(&sender, t, f, glyph::CHECK, &format!("Warp '{k}' salva!")); Ok(1)
    }
}
struct WarpCmd;
impl CommandHandler for WarpCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let k = req(&args, "nome")?.to_ascii_lowercase(); let back = loc_of(&p);
        let (loc, t, f) = with_state(|s| { s.profile_mut(&p.get_name()).last_loc = Some(back); (s.warps.get(&k).cloned(), s.theme, s.font) });
        tp(&server, &p, &loc.ok_or_else(|| err("Warp inexistente."))?).await?;
        reply(&sender, t, f, glyph::STAR, &format!("Warp '{k}'")); Ok(1)
    }
}
struct DelWarpCmd;
impl CommandHandler for DelWarpCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let k = req(&args, "nome")?.to_ascii_lowercase();
        let (ok, t, f) = with_state(|s| { let r = s.warps.remove(&k).is_some(); if r { s.core.mark(SaveBucket::Locations); } (r, s.theme, s.font) });
        if !ok { return Err(err("Warp não encontrada.")); }
        reply(&sender, t, f, glyph::CROSS, &format!("Warp '{k}' removida")); Ok(1)
    }
}
struct WarpsCmd;
impl CommandHandler for WarpsCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let _ = player_authed(&sender)?;
        let (list, t, f) = with_state(|s| (s.warps.keys().cloned().collect::<Vec<_>>(), s.theme, s.font));
        let j = if list.is_empty() { "Nenhuma warp.".into() } else { list.join(", ") };
        sender.send_message(palette::card(t, f, "Warps", &[&j])); Ok(1)
    }
}
struct TpaCmd { here: bool }
impl CommandHandler for TpaCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let tg = server.get_player_by_name(&req(&args, "jogador")?).ok_or_else(|| err("Offline."))?;
        let (pn, tn) = (p.get_name(), tg.get_name());
        if pn.eq_ignore_ascii_case(&tn) { return Err(err("Inválido.")); }
        let (t, f) = with_state(|s| { s.tpa.insert(tn.to_ascii_lowercase(), TpaReq { from: pn.clone(), here: self.here, expires: now() + 60 }); (s.theme, s.font) });
        tg.send_system_message(palette::prefix(t, f, &format!("{pn} {}! /tpaccept ou /tpdeny", if self.here { "convidou você" } else { "quer ir até você" })), false);
        reply(&sender, t, f, glyph::STAR, &format!("TPA enviado -> {tn}")); Ok(1)
    }
}
struct TpAcceptCmd;
impl CommandHandler for TpAcceptCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (opt_r, t, f) = with_state(|s| (s.tpa.remove(&p.get_name().to_ascii_lowercase()), s.theme, s.font));
        let rq = opt_r.ok_or_else(|| err("Sem pedidos."))?;
        if rq.expires < now() { return Err(err("Pedido expirado.")); }
        let o = server.get_player_by_name(&rq.from).ok_or_else(|| err("Jogador saiu."))?;
        if rq.here { let (d, b) = (loc_of(&o), loc_of(&p)); with_state(|s| s.profile_mut(&p.get_name()).last_loc = Some(b)); tp(&server, &p, &d).await?; }
        else { let (d, b) = (loc_of(&p), loc_of(&o)); with_state(|s| s.profile_mut(&o.get_name()).last_loc = Some(b)); tp(&server, &o, &d).await?; }
        reply(&sender, t, f, glyph::CHECK, "TPA aceito!"); Ok(1)
    }
}
struct TpDenyCmd;
impl CommandHandler for TpDenyCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (had, t, f) = with_state(|s| (s.tpa.remove(&p.get_name().to_ascii_lowercase()).is_some(), s.theme, s.font));
        if !had { return Err(err("Sem pedidos.")); }
        reply(&sender, t, f, glyph::CROSS, "TPA recusado"); Ok(1)
    }
}
struct BackCmd;
impl CommandHandler for BackCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let cur = loc_of(&p);
        let (opt_l, t, f) = with_state(|s| (s.profile_mut(&p.get_name()).last_loc.replace(cur), s.theme, s.font));
        tp(&server, &p, &opt_l.ok_or_else(|| err("Sem ponto anterior."))?).await?;
        reply(&sender, t, f, glyph::BOLT, "Retornando!"); Ok(1)
    }
}
struct MsgCmd;
impl CommandHandler for MsgCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let tg = server.get_player_by_name(&req(&args, "jogador")?).ok_or_else(|| err("Offline."))?;
        let (msg, pn, tn) = (req(&args, "mensagem")?, p.get_name(), tg.get_name());
        let (muted, f) = with_state(|s| {
            let m = s.profiles.get(&pn.to_ascii_lowercase()).is_some_and(|x| x.muted);
            if !m { s.profile_mut(&tn).last_reply = Some(pn.clone()); }
            (m, s.font)
        });
        if muted { return Err(err("Você está silenciado!")); }
        tg.send_system_message(palette::txt(&palette::stylize(&format!("[PM de {pn}] › {msg}"), f), ARCANE_PURPLE, false), false);
        p.send_system_message(palette::txt(&palette::stylize(&format!("[PM p/ {tn}] › {msg}"), f), ARCANE_PURPLE, false), false);
        for st in server.get_all_players() {
            let sn = st.get_name();
            if sn != pn && sn != tn && with_state(|s| s.profiles.get(&sn.to_ascii_lowercase()).is_some_and(|x| x.spy)) {
                st.send_system_message(palette::txt(&format!("[SPY {pn}→{tn}] {msg}"), palette::MUTED_SLATE, false), false);
            }
        }
        Ok(1)
    }
}
struct ReplyCmd;
impl CommandHandler for ReplyCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let (msg, pn) = (req(&args, "mensagem")?, p.get_name());
        let opt_to = with_state(|s| s.profiles.get(&pn.to_ascii_lowercase()).and_then(|x| x.last_reply.clone()));
        let tg = server.get_player_by_name(&opt_to.ok_or_else(|| err("Sem PM recente."))?).ok_or_else(|| err("Offline."))?;
        let tn = tg.get_name();
        tg.send_system_message(palette::txt(&format!("[PM de {pn}] › {msg}"), ARCANE_PURPLE, false), false);
        p.send_system_message(palette::txt(&format!("[PM p/ {tn}] › {msg}"), ARCANE_PURPLE, false), false);
        Ok(1)
    }
}
struct AfkCmd;
impl CommandHandler for AfkCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (on, t, f) = with_state(|s| { let pr = s.profile_mut(&p.get_name()); pr.afk = !pr.afk; (pr.afk, s.theme, s.font) });
        reply(&sender, t, f, glyph::DIAMOND, if on { "AFK ON" } else { "AFK OFF" }); Ok(1)
    }
}
struct PingCmd;
impl CommandHandler for PingCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let tg = match opt(&args, "jogador") { Some(n) => server.get_player_by_name(&n).ok_or_else(|| err("Offline."))?, None => p };
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::BOLT, &format!("{}: {}ms", tg.get_name(), tg.get_ping())); Ok(1)
    }
}
struct CoordsCmd;
impl CommandHandler for CoordsCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let pos = p.get_position();
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::DIAMOND, &format!("{} | {:.0} {:.0} {:.0}", p.get_world().get_name(), pos.0, pos.1, pos.2)); Ok(1)
    }
}
struct StatsCmd;
impl CommandHandler for StatsCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let tgt = opt(&args, "jogador").unwrap_or_else(|| p.get_name());
        let (bal, rk, xp, dt, mn, pl, cl, t, f) = with_state(|s| {
            let pr = s.profiles.get(&tgt.to_ascii_lowercase());
            (
                pr.map(|x| x.balance).unwrap_or(0),
                pr.map(|x| x.rank.clone()).unwrap_or_else(|| "Viajante".into()),
                pr.map(|x| x.rank_xp).unwrap_or(0),
                pr.map(|x| x.deaths).unwrap_or(0),
                pr.map(|x| x.blocks_mined).unwrap_or(0),
                pr.map(|x| x.crops_planted).unwrap_or(0),
                pr.and_then(|x| x.clan.clone()).unwrap_or_else(|| "Nenhum".into()),
                s.theme, s.font,
            )
        });
        let mult = ranks::spec_of(&rk).multiplier;
        sender.send_message(palette::card(t, f, &format!("Perfil: {tgt}"), &[
            &format!("♛ {rk} ({xp} XP • {mult}x)"),
            &format!("🛡 Clã: {cl} | ✦ ${bal}"),
            &format!("☠ Mortes: {dt} | ⛏ Blocos: {mn} | 🌱 Plantios: {pl}"),
        ]));
        Ok(1)
    }
}
struct ReportCmd;
impl CommandHandler for ReportCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (tn, rs, au) = (req(&args, "jogador")?, req(&args, "motivo")?, p.get_name());
        let (t, f) = with_state(|s| { s.shield.audit(&au, "REPORT", format!("{tn}: {rs}")); s.core.mark(SaveBucket::Security); (s.theme, s.font) });
        for st in server.get_all_players() {
            if st.has_permission(OP_PERM.to_string()).await {
                st.send_system_message(palette::card(PaletteTheme::ScarletEclipse, f, "DENÚNCIA", &[&format!("{au} → {tn}"), &rs]), false);
            }
        }
        reply(&sender, t, f, glyph::CHECK, "Denúncia enviada!"); Ok(1)
    }
}
struct BalCmd;
impl CommandHandler for BalCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let tgt = opt(&args, "jogador").unwrap_or_else(|| p.get_name());
        let (b, rk, t, f) = with_state(|s| {
            let pr = s.profiles.get(&tgt.to_ascii_lowercase());
            (pr.map(|x| x.balance).unwrap_or(0), pr.map(|x| x.rank.clone()).unwrap_or_else(|| "Viajante".into()), s.theme, s.font)
        });
        reply(&sender, t, f, glyph::STAR, &format!("{tgt}: ${b} ({rk})")); Ok(1)
    }
}
struct PayCmd;
impl CommandHandler for PayCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (tn, pn) = (req(&args, "jogador")?, p.get_name());
        let amt: u64 = req(&args, "valor")?.parse().map_err(|_| err("Valor inválido."))?;
        if amt == 0 || pn.eq_ignore_ascii_case(&tn) { return Err(err("Transferência inválida.")); }
        let tk = tn.to_ascii_lowercase();
        let (r, t, f) = with_state(|s| {
            if !s.profiles.contains_key(&tk) && server.get_player_by_name(&tn).is_none() {
                return (Err("Jogador não encontrado no servidor."), s.theme, s.font);
            }
            if s.profile_mut(&pn).balance < amt { (Err("Saldo insuficiente."), s.theme, s.font) }
            else {
                s.profile_mut(&pn).balance -= amt;
                let tax = (amt / 20).max(1);
                let received = amt.saturating_sub(tax);
                s.profile_mut(&tn).balance = s.profile_mut(&tn).balance.saturating_add(received);
                s.core.mark(SaveBucket::Economy);
                (Ok(()), s.theme, s.font)
            }
        });
        r.map_err(err)?;
        if let Some(tg) = server.get_player_by_name(&tn) {
            let tax = (amt / 20).max(1);
            let received = amt.saturating_sub(tax);
            tg.show_actionbar(palette::toast(t, f, glyph::STAR, &format!("+${received} de {pn}! (taxa ${tax})")));
        }
        reply(&sender, t, f, glyph::STAR, &format!("Pagou ${amt} -> {tn}")); Ok(1)
    }
}

struct DailyCmd;
impl CommandHandler for DailyCmd {
    async fn handle(&self, sender: CommandSender, _server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let name = p.get_name();
        let now_secs = now();
        let (result, t, f) = with_state(|s| {
            let pr = s.profile_mut(&name);
            if now_secs.saturating_sub(pr.last_daily) < 86_400 {
                let left = 86_400 - now_secs.saturating_sub(pr.last_daily);
                (Err(format!("Recompensa diária disponível em {}h {}m.", left / 3600, (left % 3600) / 60)), s.theme, s.font)
            } else {
                let reward = 1_000 + ranks::spec_of(&pr.rank).bonus;
                pr.last_daily = now_secs;
                pr.balance = pr.balance.saturating_add(reward);
                s.core.mark(SaveBucket::Economy);
                (Ok(reward), s.theme, s.font)
            }
        });
        match result {
            Ok(reward) => reply(&sender, t, f, glyph::STAR, &format!("Recompensa diária: +${reward}")),
            Err(wait) => return Err(err(&wait)),
        }
        Ok(1)
    }
}
struct BalTopCmd;
impl CommandHandler for BalTopCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let _ = player_authed(&sender)?;
        let (top, t, f) = with_state(|s| {
            let mut v: Vec<_> = s.profiles.iter().map(|(n, pr)| (n.clone(), pr.balance)).collect();
            v.sort_by(|a, b| b.1.cmp(&a.1)); v.truncate(5); (v, s.theme, s.font)
        });
        let lines: Vec<String> = top.into_iter().enumerate().map(|(i, (n, b))| format!("#{} {} — ${}", i + 1, n, b)).collect();
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        sender.send_message(palette::card(t, f, "Top Rubis", &refs)); Ok(1)
    }
}
struct EcoCmd;
impl CommandHandler for EcoCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let (ac, tgt) = (req(&args, "acao")?, req(&args, "jogador")?);
        let amt: u64 = req(&args, "valor")?.parse().map_err(|_| err("Valor inválido."))?;
        let (bal, t, f) = with_state(|s| {
            let b = {
                let pr = s.profile_mut(&tgt);
                match ac.to_ascii_lowercase().as_str() {
                    "give" | "add" => pr.balance = pr.balance.saturating_add(amt),
                    "take" => pr.balance = pr.balance.saturating_sub(amt),
                    "set" => pr.balance = amt,
                    _ => {}
                }
                pr.balance
            };
            s.core.mark(SaveBucket::Economy);
            (b, s.theme, s.font)
        });
        reply(&sender, t, f, glyph::STAR, &format!("{tgt}: ${bal}")); Ok(1)
    }
}
struct MarketCmd;
impl CommandHandler for MarketCmd {
    async fn handle(&self, sender: CommandSender, server: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit();
        let p = player_authed(&sender)?;
        let seller = p.get_name();
        let action = opt(&args, "acao").unwrap_or_else(|| "listar".into()).to_ascii_lowercase();
        let (t, f) = with_state(|s| (s.theme, s.font));

        match action.as_str() {
            "vender" => {
                let item_id = req(&args, "item").map_err(|_| err("Use: /shopping vender <id_item> <quantidade> <preco>"))?;
                let count: u8 = opt(&args, "quantidade").unwrap_or_else(|| "1".into()).parse().map_err(|_| err("Quantidade inválida."))?;
                let price: u64 = opt(&args, "preco").unwrap_or_default().parse().map_err(|_| err("Preço inválido."))?;
                if count == 0 || count > 64 { return Err(err("Quantidade deve estar entre 1 e 64.")); }
                if price == 0 { return Err(err("O preço deve ser maior que zero.")); }

                let inv = p.get_inventory();
                let inventory = inv.as_inventory();
                let available = inventory.count_item(&item_id);
                if available < count as u32 { return Err(err("Você não possui quantidade suficiente deste item.")); }
                let left = inventory.remove_by_id(item_id.clone(), count as u32).await;
                let removed = (count as u32).saturating_sub(left);
                inv.sync();
                if removed == 0 { return Err(err("Não foi possível remover o item.")); }

                let (listing_id, listings) = with_state(|s| {
                    let id = s.market_next_id;
                    s.market_next_id = s.market_next_id.saturating_add(1);
                    s.market.push(MarketListing {
                        id,
                        seller: seller.clone(),
                        item_id: item_id.clone(),
                        count: removed as u8,
                        price,
                        created_at: now(),
                    });
                    s.core.mark(SaveBucket::Economy);
                    (id, s.market.len())
                });
                reply(&sender, t, f, glyph::STAR, &format!("Anúncio #{listing_id} criado ({removed}x) • ${price} • {listings} anúncios"));
            }
            "comprar" => {
                let listing_id: u64 = opt(&args, "item").unwrap_or_default().parse().map_err(|_| err("Use: /shopping comprar <id>"))?;
                let listing = with_state(|s| s.market.iter().find(|x| x.id == listing_id).cloned());
                let listing = listing.ok_or_else(|| err("Anúncio não encontrado."))?;
                if listing.seller.eq_ignore_ascii_case(&seller) { return Err(err("Você não pode comprar seu próprio anúncio.")); }

                let balance = with_state(|s| s.profile_mut(&seller).balance);
                if balance < listing.price { return Err(err(&format!("Saldo insuficiente. Preço: ${}", listing.price))); }

                let inventory = p.get_inventory();
                inventory.give_item(ItemStack::new(&listing.item_id, listing.count), true).await;
                inventory.sync();
                with_state(|s| {
                    s.profile_mut(&seller).balance = s.profile_mut(&seller).balance.saturating_sub(listing.price);
                    s.profile_mut(&listing.seller).balance = s.profile_mut(&listing.seller).balance.saturating_add(listing.price);
                    s.market.retain(|x| x.id != listing_id);
                    s.core.mark(SaveBucket::Economy);
                });
                if let Some(seller_player) = server.get_player_by_name(&listing.seller) {
                    seller_player.show_actionbar(palette::toast(t, f, glyph::STAR, &format!("Venda realizada: {}x {} (+${})", listing.count, listing.item_id, listing.price)));
                }
                reply(&sender, t, f, glyph::CHECK, &format!("Comprou {}x {} por ${}", listing.count, listing.item_id, listing.price));
            }
            "remover" => {
                let listing_id: u64 = opt(&args, "item").unwrap_or_default().parse().map_err(|_| err("Use: /shopping remover <id>"))?;
                let listing = with_state(|s| s.market.iter().find(|x| x.id == listing_id && x.seller.eq_ignore_ascii_case(&seller)).cloned());
                let listing = listing.ok_or_else(|| err("Anúncio não encontrado ou você não é o vendedor."))?;
                let inventory = p.get_inventory();
                inventory.give_item(ItemStack::new(&listing.item_id, listing.count), true).await;
                inventory.sync();
                with_state(|s| {
                    s.market.retain(|x| x.id != listing_id);
                    s.core.mark(SaveBucket::Economy);
                });
                reply(&sender, t, f, glyph::CHECK, &format!("Anúncio #{listing_id} removido."));
            }
            "listar" | _ => {
                let listings = with_state(|s| s.market.clone());
                if listings.is_empty() {
                    reply(&sender, t, f, glyph::STAR, "Nenhum item no shopping.");
                } else {
                    let lines: Vec<String> = listings.iter().take(20).map(|x| format!("#{} {}x {} — ${} ({})", x.id, x.count, x.item_id, x.price, x.seller)).collect();
                    let refs: Vec<&str> = lines.iter().map(|x| x.as_str()).collect();
                    sender.send_message(palette::card(t, f, "Shopping dos Jogadores", &refs));
                }
            }
        }
        Ok(1)
    }
}
struct ShopCmd;
impl CommandHandler for ShopCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (bal, t, f) = with_state(|s| (s.profile_mut(&p.get_name()).balance, s.theme, s.font));
        menus::open_shop(&p, ShopMode::Buy, bal, t, f).await; Ok(1)
    }
}
struct SellCmd;
impl CommandHandler for SellCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let pinv = p.get_inventory();
        let hi = pinv.get_main_hand().ok_or_else(|| err("Segure um item!"))?;
        let cnt = hi.get_count().await as u64; if cnt == 0 { return Err(err("Mão vazia.")); }
        let mut mo = None;
        for o in menus::OFFERS { if hi.matches_item(o.id).await { mo = Some(o); break; } }
        let base = mo.map(|o| ((o.sell * cnt) / o.qty as u64).max(cnt * 3)).unwrap_or(cnt * 4);
        pinv.set_main_hand(None).await; pinv.sync();
        let name = p.get_name();
        let (g, b, t, f) = with_state(|s| {
            let (g, b) = {
                let pr = s.profile_mut(&name);
                let fg = ((base as f64) * ranks::spec_of(&pr.rank).multiplier).round() as u64;
                pr.balance = pr.balance.saturating_add(fg);
                (fg, pr.balance)
            };
            s.core.mark(SaveBucket::Economy);
            (g, b, s.theme, s.font)
        });
        reply(&sender, t, f, glyph::STAR, &format!("+${g} • Saldo: ${b}")); Ok(1)
    }
}
struct SellAllCmd;
impl CommandHandler for SellAllCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?; let pinv = p.get_inventory(); let inv = pinv.as_inventory();
        let (mut ti, mut te) = (0u32, 0u64);
        for o in menus::OFFERS {
            let c = inv.count_item(o.id);
            if c > 0 {
                let left = inv.remove_by_id(o.id.to_string(), c).await;
                let sold = c.saturating_sub(left);
                if sold > 0 { ti += sold; te += ((o.sell * sold as u64) / o.qty as u64).max(sold as u64); }
            }
        }
        if ti == 0 { return Err(err("Nenhum item da loja no inventário.")); }
        pinv.sync(); let name = p.get_name();
        let (g, b, t, f) = with_state(|s| {
            let (g, b) = {
                let pr = s.profile_mut(&name);
                let fg = ((te as f64) * ranks::spec_of(&pr.rank).multiplier).round() as u64;
                pr.balance = pr.balance.saturating_add(fg);
                (fg, pr.balance)
            };
            s.core.mark(SaveBucket::Economy);
            (g, b, s.theme, s.font)
        });
        reply(&sender, t, f, glyph::STAR, &format!("SellAll: {ti} (+${g}) • ${b}")); Ok(1)
    }
}
struct RankCmd;
impl CommandHandler for RankCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (rk, xp, t, f) = with_state(|s| { let pr = s.profile_mut(&p.get_name()); (pr.rank.clone(), pr.rank_xp, s.theme, s.font) });
        let sp = ranks::spec_of(&rk);
        sender.send_message(palette::card(t, f, "Seu Rank", &[
            &format!("♛ {rk} • {}x Ganhos • {} Homes", sp.multiplier, sp.max_homes),
            &format!("XP: {xp} [{}]", ranks::bar_wide(xp, &rk)),
            "Use /rankup para acelerar com Rubis!",
        ]));
        Ok(1)
    }
}
struct RankUpCmd;
impl CommandHandler for RankUpCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let msg = try_rankup(&p, &server).await;
        let (t, f) = with_state(|s| (s.theme, s.font));
        reply(&sender, t, f, glyph::CROWN, &msg); Ok(1)
    }
}
struct SetRankCmd;
impl CommandHandler for SetRankCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let (tgt, rk) = (req(&args, "jogador")?, req(&args, "rank")?);
        let sp = ranks::spec_of(&rk);
        let (t, f) = with_state(|s| {
            { let pr = s.profile_mut(&tgt); pr.rank = sp.name.to_string(); pr.rank_weight = sp.weight; }
            s.core.mark(SaveBucket::Ranks);
            (s.theme, s.font)
        });
        reply(&sender, t, f, glyph::CROWN, &format!("{tgt} -> {}", sp.name)); Ok(1)
    }
}
struct ThemeCmd;
impl CommandHandler for ThemeCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let nt = PaletteTheme::parse(&req(&args, "tema")?).ok_or_else(|| err("Temas: obsidian, eclipse, gold, amethyst, ash"))?;
        let f = with_state(|s| { s.theme = nt; s.core.mark(SaveBucket::Ranks); s.font });
        reply(&sender, nt, f, glyph::STAR, &format!("Tema: {nt:?}")); Ok(1)
    }
}
struct ThemesCmd;
impl CommandHandler for ThemesCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let p = player_authed(&sender)?;
        let (t, f) = with_state(|s| (s.theme, s.font));
        menus::open_themes(&p, t, f).await; Ok(1)
    }
}
struct FontCmd;
impl CommandHandler for FontCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let nf = TextFont::parse(&req(&args, "fonte")?).ok_or_else(|| err("Fontes: smallcaps, bold, runic, clean"))?;
        let t = with_state(|s| { s.font = nf; s.core.mark(SaveBucket::Ranks); s.theme });
        reply(&sender, t, nf, glyph::STAR, &format!("Fonte: {nf:?}")); Ok(1)
    }
}
struct LogoCmd;
impl CommandHandler for LogoCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, args: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?;
        let nl = HeaderLogo::parse(&req(&args, "logo")?).ok_or_else(|| err("Logos: simple, eclipse, arcane"))?;
        let (t, f) = with_state(|s| { s.logo = nl; s.core.mark(SaveBucket::Ranks); (s.theme, s.font) });
        reply(&sender, t, f, glyph::STAR, &format!("Logo TAB: {nl:?}")); Ok(1)
    }
}
struct HudCmd;
impl CommandHandler for HudCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let p = player_authed(&sender)?;
        let (on, t, f) = with_state(|s| { let pr = s.profile_mut(&p.get_name()); pr.hud = !pr.hud; (pr.hud, s.theme, s.font) });
        reply(&sender, t, f, glyph::BOLT, if on { "HUD ON" } else { "HUD OFF" }); Ok(1)
    }
}
struct TpsCmd;
impl CommandHandler for TpsCmd {
    async fn handle(&self, sender: CommandSender, server: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let mspt = server.get_mspt(); let on = server.get_all_players().len();
        let (tps, m, t, f) = with_state(|s| { let m = s.perf.sample(mspt); (s.perf.tps(), m, s.theme, s.font) });
        reply(&sender, t, f, glyph::GEAR, &format!("TPS {tps:.1} • {mspt:.1}ms ({m:?}) • {on} on")); Ok(1)
    }
}
struct InfoCmd;
impl CommandHandler for InfoCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let (v, cc, t, f) = with_state(|s| (s.core.version, s.core.cmd_count, s.theme, s.font));
        sender.send_message(palette::card(t, f, "SimpleSMP Suite", &[
            &format!("v{v} • PumpkinMC 0.3.0 • Escuro/Escarlate/Ouro/Roxo"),
            "Auth 2FA • Clãs • Eventos • Menus • Loja OP • Baú do Fim",
            &format!("Comandos processados: {cc} • Use /ajuda ou /menu"),
        ])); Ok(1)
    }
}
struct HelpCmd;
impl CommandHandler for HelpCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); let (t, f) = with_state(|s| (s.theme, s.font));
        sender.send_message(palette::card(t, f, "Comandos SimpleSMP", &[
            "Geral: /menu • /ajuda • /simplesmp • /hud • /tps",
            "Conta: /register /login /changepass /autologin /logout",
            "Eco: /shop /sell /sellall /daily /shopping /bal /pay /baltop /rank /rankup",
            "Clãs & Baú: /clan /c <msg> /ec (Baú do Fim virtual)",
            "TP: /spawn /sethome /home /delhome /homes /warp /tpa /back",
            "Evento & Social: /evento status|entrar /msg /r /afk /report /suicide",
        ])); Ok(1)
    }
}
struct StaffHelpCmd;
impl CommandHandler for StaffHelpCmd {
    async fn handle(&self, sender: CommandSender, _s: Server, _a: ConsumedArgs) -> Result<i32, CommandError> {
        hit(); staff(&sender).await?; let (t, f) = with_state(|s| (s.theme, s.font));
        sender.send_message(palette::card(t, f, "Comandos Staff (2FA)", &[
            "Painéis: /admin • /invsee <nick> • /endersee <nick> • /themes",
            "Evento: /evento setlocal | iniciar <preset> [s] | avancar | parar | premio",
            "Mod: /vanish /gm /tp /tphere /tpall /heal /feed /freeze /unfreeze",
            "Mundo: /tempo dia|noite /clima limpo|chuva|tempestade",
            "Punição: /kick /ban /unban /mute /unmute /lockchat /cc /slowchat",
            "Segurança: /2fa trocar <old> <new> /opguard /seclog /passe <tag>",
            "Sistema: /eco /setrank /setspawn /setwarp /delwarp /salvar /som /logo /font",
        ])); Ok(1)
    }
}

async fn reg(ctx: &Context, p: &str, d: &str, def: PermissionDefault, c: Command) {
    let node = format!("{PLUGIN_ID}:command.{p}");
    let _ = ctx.register_permission(&Permission { node: node.clone(), description: d.into(), default: def, children: vec![] });
    ctx.register_command(c, node).await;
}

pub async fn register_all(ctx: &Context) {
    let w = ArgumentType::String(StringType::SingleWord);
    let g = ArgumentType::String(StringType::Greedy);
    let a = PermissionDefault::Allow;
    let o1 = PermissionDefault::Op(PermissionLevel::One);
    let o2 = PermissionDefault::Op(PermissionLevel::Two);
    let o3 = PermissionDefault::Op(PermissionLevel::Three);

    reg(ctx, "ajuda", "Ajuda", a, Command::new(&["ajuda".into(), "help".into(), "cmds".into()], "Ajuda").execute(HelpCmd)).await;
    reg(ctx, "staffajuda", "Ajuda Staff", o1, Command::new(&["staffajuda".into(), "ahelp".into()], "Ajuda Staff").execute(StaffHelpCmd)).await;
    reg(ctx, "menu", "Central SimpleSMP", a, Command::new(&["menu".into(), "hub".into()], "Central").execute(MenuCmd)).await;
    reg(ctx, "admin", "Painel Staff", o1, Command::new(&["admin".into(), "painel".into()], "Painel Staff").execute(AdminCmd)).await;
    reg(ctx, "simplesmp", "Info SimpleSMP", a, Command::new(&["simplesmp".into(), "ss".into()], "Info").execute(InfoCmd)).await;

    reg(ctx, "register", "Registrar", a, Command::new(&["register".into(), "reg".into()], "Registrar").then(CommandNode::argument("senha", &w).then(CommandNode::argument("confirmar", &w).execute(RegisterCmd)))).await;
    reg(ctx, "login", "Login", a, Command::new(&["login".into(), "l".into()], "Login").then(CommandNode::argument("senha", &w).execute(LoginCmd))).await;
    reg(ctx, "2fa", "2FA Staff", a, Command::new(&["2fa".into(), "pin".into()], "2FA")
        .then(CommandNode::literal("trocar").then(CommandNode::argument("antigo", &w).then(CommandNode::argument("novo", &w).execute(TwoFaChangeCmd))))
        .then(CommandNode::argument("codigo", &w).execute(TwoFaCmd))).await;
    reg(ctx, "changepass", "Trocar senha", a, Command::new(&["changepass".into()], "Trocar senha").then(CommandNode::argument("antiga", &w).then(CommandNode::argument("nova", &w).execute(ChangePassCmd)))).await;
    reg(ctx, "autologin", "AutoLogin", a, Command::new(&["autologin".into()], "AutoLogin").execute(AutoLoginCmd)).await;
    reg(ctx, "logout", "Logout", a, Command::new(&["logout".into()], "Logout").execute(LogoutCmd)).await;
    reg(ctx, "opguard", "OpGuard", o3, Command::new(&["opguard".into()], "OpGuard").then(CommandNode::argument("acao", &w).execute(OpGuardCmd).then(CommandNode::argument("jogador", &w).execute(OpGuardCmd)))).await;
    reg(ctx, "seclog", "Auditoria", o2, Command::new(&["seclog".into(), "securitylog".into()], "Auditoria").execute(SecLogCmd)).await;
    reg(ctx, "passe", "Gerar passe HMAC", o2, Command::new(&["passe".into(), "convite".into()], "Passe").then(CommandNode::argument("etiqueta", &w).execute(PassCodeCmd))).await;

    reg(ctx, "evento", "Eventos SimpleSMP", a, Command::new(&["evento".into(), "event".into()], "Evento")
        .execute(EventCmd)
        .then(CommandNode::argument("acao", &w).execute(EventCmd)
            .then(CommandNode::argument("arg1", &w).execute(EventCmd)
                .then(CommandNode::argument("arg2", &w).execute(EventCmd))))).await;

    reg(ctx, "clan", "Clãs", a, Command::new(&["clan".into(), "cla".into()], "Clãs").execute(ClanHelpCmd)
        .then(CommandNode::literal("criar").then(CommandNode::argument("tag", &w).then(CommandNode::argument("nome", &g).execute(ClanCreateCmd))))
        .then(CommandNode::literal("banco").then(CommandNode::argument("op", &w).then(CommandNode::argument("valor", &w).execute(ClanBankCmd))))
        .then(CommandNode::argument("sub", &w).execute(ClanSub1Cmd).then(CommandNode::argument("arg", &w).execute(ClanSub2Cmd)))).await;
    reg(ctx, "c", "Chat do clã", a, Command::new(&["c".into(), "cchat".into()], "Chat clã").then(CommandNode::argument("mensagem", &g).execute(ClanChatCmd))).await;

    reg(ctx, "gm", "Gamemode", o2, Command::new(&["gm".into(), "gamemode".into()], "GM").then(CommandNode::argument("modo", &w).execute(GmCmd).then(CommandNode::argument("jogador", &w).execute(GmCmd)))).await;
    reg(ctx, "vanish", "Vanish", o1, Command::new(&["vanish".into(), "v".into()], "Vanish").execute(VanishCmd)).await;
    reg(ctx, "invsee", "InvSee", o1, Command::new(&["invsee".into()], "InvSee").then(CommandNode::argument("jogador", &w).execute(InvseeCmd))).await;
    reg(ctx, "endersee", "EnderSee", o1, Command::new(&["endersee".into()], "EnderSee").execute(EnderSeeCmd).then(CommandNode::argument("jogador", &w).execute(EnderSeeCmd))).await;
    reg(ctx, "ec", "Baú do Fim", a, Command::new(&["ec".into(), "enderchest".into()], "Baú do Fim").execute(EcCmd)).await;
    reg(ctx, "tp", "TP", o1, Command::new(&["tp".into()], "TP").then(CommandNode::argument("jogador", &w).execute(TpCmd))).await;
    reg(ctx, "tphere", "TPHere", o1, Command::new(&["tphere".into()], "TPHere").then(CommandNode::argument("jogador", &w).execute(TpHereCmd))).await;
    reg(ctx, "tpall", "TPAll", o2, Command::new(&["tpall".into()], "TPAll").execute(TpAllCmd)).await;
    reg(ctx, "heal", "Heal", o2, Command::new(&["heal".into()], "Heal").execute(HealCmd).then(CommandNode::argument("jogador", &w).execute(HealCmd))).await;
    reg(ctx, "feed", "Feed", o2, Command::new(&["feed".into()], "Feed").execute(FeedCmd).then(CommandNode::argument("jogador", &w).execute(FeedCmd))).await;
    reg(ctx, "freeze", "Freeze", o1, Command::new(&["freeze".into()], "Freeze").then(CommandNode::argument("jogador", &w).execute(FreezeCmd { on: true }))).await;
    reg(ctx, "unfreeze", "Unfreeze", o1, Command::new(&["unfreeze".into()], "Unfreeze").then(CommandNode::argument("jogador", &w).execute(FreezeCmd { on: false }))).await;
    reg(ctx, "kick", "Kick", o1, Command::new(&["kick".into()], "Kick").then(CommandNode::argument("jogador", &w).execute(KickCmd).then(CommandNode::argument("motivo", &g).execute(KickCmd)))).await;
    reg(ctx, "ban", "Ban", o2, Command::new(&["ban".into()], "Ban").then(CommandNode::argument("jogador", &w).execute(BanCmd).then(CommandNode::argument("motivo", &g).execute(BanCmd)))).await;
    reg(ctx, "unban", "Unban", o2, Command::new(&["unban".into(), "pardon".into()], "Unban").then(CommandNode::argument("jogador", &w).execute(UnbanCmd))).await;
    reg(ctx, "mute", "Mute", o1, Command::new(&["mute".into()], "Mute").then(CommandNode::argument("jogador", &w).execute(MuteCmd { on: true }))).await;
    reg(ctx, "unmute", "Unmute", o1, Command::new(&["unmute".into()], "Unmute").then(CommandNode::argument("jogador", &w).execute(MuteCmd { on: false }))).await;
    reg(ctx, "sc", "Chat Staff", o1, Command::new(&["sc".into(), "staffchat".into()], "Chat Staff").then(CommandNode::argument("mensagem", &g).execute(ScCmd))).await;
    reg(ctx, "spy", "SocialSpy", o2, Command::new(&["spy".into(), "socialspy".into()], "Spy").execute(SpyCmd)).await;
    reg(ctx, "bc", "Aviso global", o2, Command::new(&["bc".into(), "broadcast".into(), "aviso".into()], "Aviso").then(CommandNode::argument("mensagem", &g).execute(BcCmd))).await;
    reg(ctx, "clearlag", "ClearLag", o2, Command::new(&["clearlag".into()], "ClearLag").execute(ClearLagCmd)).await;
    reg(ctx, "lockchat", "Travar chat", o1, Command::new(&["lockchat".into()], "LockChat").execute(LockChatCmd)).await;
    reg(ctx, "clearchat", "Limpar chat", o1, Command::new(&["clearchat".into(), "cc".into()], "ClearChat").execute(ClearChatCmd)).await;
    reg(ctx, "slowchat", "SlowChat", o1, Command::new(&["slowchat".into()], "SlowChat").then(CommandNode::argument("segundos", &w).execute(SlowChatCmd))).await;
    reg(ctx, "tempo", "Tempo do mundo", o2, Command::new(&["tempo".into(), "time".into()], "Tempo").then(CommandNode::argument("acao", &w).execute(TimeCmd))).await;
    reg(ctx, "clima", "Clima do mundo", o2, Command::new(&["clima".into(), "weather".into()], "Clima").then(CommandNode::argument("acao", &w).execute(WeatherCmd))).await;
    reg(ctx, "suicide", "Suicídio", a, Command::new(&["suicide".into(), "morrer".into(), "killme".into()], "Suicídio").execute(SuicideCmd)).await;
    reg(ctx, "maintenance", "Manutenção", o3, Command::new(&["maintenance".into(), "manutencao".into()], "Manutenção").execute(MaintCmd)).await;
    reg(ctx, "salvar", "Salvar DB", o2, Command::new(&["salvar".into(), "savedb".into()], "Salvar DB").execute(SaveCmd)).await;
    reg(ctx, "som", "Sons evento", o2, Command::new(&["som".into(), "sounds".into()], "Alterna sons").execute(SoundCmd)).await;

    reg(ctx, "setspawn", "SetSpawn", o2, Command::new(&["setspawn".into()], "SetSpawn").execute(SetSpawnCmd)).await;
    reg(ctx, "spawn", "Spawn", a, Command::new(&["spawn".into()], "Spawn").execute(SpawnCmd)).await;
    reg(ctx, "sethome", "SetHome", a, Command::new(&["sethome".into()], "SetHome").execute(SetHomeCmd).then(CommandNode::argument("nome", &w).execute(SetHomeCmd))).await;
    reg(ctx, "home", "Home", a, Command::new(&["home".into()], "Home").execute(HomeCmd).then(CommandNode::argument("nome", &w).execute(HomeCmd))).await;
    reg(ctx, "delhome", "DelHome", a, Command::new(&["delhome".into()], "DelHome").then(CommandNode::argument("nome", &w).execute(DelHomeCmd))).await;
    reg(ctx, "homes", "Homes", a, Command::new(&["homes".into()], "Homes").execute(HomesCmd)).await;
    reg(ctx, "setwarp", "SetWarp", o2, Command::new(&["setwarp".into()], "SetWarp").then(CommandNode::argument("nome", &w).execute(SetWarpCmd))).await;
    reg(ctx, "warp", "Warp", a, Command::new(&["warp".into()], "Warp").then(CommandNode::argument("nome", &w).execute(WarpCmd))).await;
    reg(ctx, "delwarp", "DelWarp", o2, Command::new(&["delwarp".into()], "DelWarp").then(CommandNode::argument("nome", &w).execute(DelWarpCmd))).await;
    reg(ctx, "warps", "Warps", a, Command::new(&["warps".into()], "Warps").execute(WarpsCmd)).await;
    reg(ctx, "tpa", "TPA", a, Command::new(&["tpa".into()], "TPA").then(CommandNode::argument("jogador", &w).execute(TpaCmd { here: false }))).await;
    reg(ctx, "tpahere", "TPAHere", a, Command::new(&["tpahere".into()], "TPAHere").then(CommandNode::argument("jogador", &w).execute(TpaCmd { here: true }))).await;
    reg(ctx, "tpaccept", "TPAccept", a, Command::new(&["tpaccept".into(), "tpyes".into()], "TPAccept").execute(TpAcceptCmd)).await;
    reg(ctx, "tpdeny", "TPDeny", a, Command::new(&["tpdeny".into(), "tpno".into()], "TPDeny").execute(TpDenyCmd)).await;
    reg(ctx, "back", "Back", a, Command::new(&["back".into()], "Back").execute(BackCmd)).await;

    reg(ctx, "msg", "PM", a, Command::new(&["msg".into(), "tell".into(), "w".into()], "PM").then(CommandNode::argument("jogador", &w).then(CommandNode::argument("mensagem", &g).execute(MsgCmd)))).await;
    reg(ctx, "reply", "Reply", a, Command::new(&["reply".into(), "r".into()], "Reply").then(CommandNode::argument("mensagem", &g).execute(ReplyCmd))).await;
    reg(ctx, "afk", "AFK", a, Command::new(&["afk".into()], "AFK").execute(AfkCmd)).await;
    reg(ctx, "ping", "Ping", a, Command::new(&["ping".into()], "Ping").execute(PingCmd).then(CommandNode::argument("jogador", &w).execute(PingCmd))).await;
    reg(ctx, "coords", "Coords", a, Command::new(&["coords".into(), "compass".into()], "Coords").execute(CoordsCmd)).await;
    reg(ctx, "stats", "Stats", a, Command::new(&["stats".into(), "perfil".into()], "Stats").execute(StatsCmd).then(CommandNode::argument("jogador", &w).execute(StatsCmd))).await;
    reg(ctx, "report", "Report", a, Command::new(&["report".into(), "denunciar".into()], "Report").then(CommandNode::argument("jogador", &w).then(CommandNode::argument("motivo", &g).execute(ReportCmd)))).await;

    reg(ctx, "bal", "Saldo", a, Command::new(&["bal".into(), "money".into(), "saldo".into()], "Saldo").execute(BalCmd).then(CommandNode::argument("jogador", &w).execute(BalCmd))).await;
    reg(ctx, "pay", "Pagar", a, Command::new(&["pay".into(), "pagar".into()], "Pagar").then(CommandNode::argument("jogador", &w).then(CommandNode::argument("valor", &w).execute(PayCmd)))).await;
    reg(ctx, "baltop", "Top Rubis", a, Command::new(&["baltop".into()], "Top Rubis").execute(BalTopCmd)).await;
    reg(ctx, "eco", "Eco", o3, Command::new(&["eco".into()], "Eco").then(CommandNode::argument("acao", &w).then(CommandNode::argument("jogador", &w).then(CommandNode::argument("valor", &w).execute(EcoCmd))))).await;
    reg(ctx, "daily", "Recompensa diária", a, Command::new(&["daily".into(), "diario".into(), "recompensa".into()], "Recompensa diária").execute(DailyCmd)).await;
    reg(ctx, "shopping", "Shopping dos jogadores", a, Command::new(&["shopping".into(), "mercado".into(), "market".into()], "Shopping")
        .execute(MarketCmd)
        .then(CommandNode::argument("acao", &w)
            .execute(MarketCmd)
            .then(CommandNode::argument("item", &w)
                .execute(MarketCmd)
                .then(CommandNode::argument("quantidade", &w)
                    .execute(MarketCmd)
                    .then(CommandNode::argument("preco", &w).execute(MarketCmd)))))).await;
    reg(ctx, "shop", "Loja", a, Command::new(&["shop".into(), "loja".into()], "Loja").execute(ShopCmd)).await;
    reg(ctx, "sell", "Vender mão", a, Command::new(&["sell".into(), "vender".into()], "Vender mão").execute(SellCmd)).await;
    reg(ctx, "sellall", "Vender tudo", a, Command::new(&["sellall".into(), "vendertudo".into()], "Vender tudo").execute(SellAllCmd)).await;
    reg(ctx, "rank", "Rank", a, Command::new(&["rank".into(), "ranks".into()], "Rank").execute(RankCmd)).await;
    reg(ctx, "rankup", "RankUp", a, Command::new(&["rankup".into()], "RankUp").execute(RankUpCmd)).await;
    reg(ctx, "setrank", "SetRank", o3, Command::new(&["setrank".into()], "SetRank").then(CommandNode::argument("jogador", &w).then(CommandNode::argument("rank", &w).execute(SetRankCmd)))).await;
    reg(ctx, "kits", "Kits", a, Command::new(&["kit".into(), "kits".into()], "Kits").execute(KitsCmd).then(CommandNode::argument("nome", &w).execute(KitsCmd))).await;

    reg(ctx, "theme", "Tema", o2, Command::new(&["theme".into(), "tema".into()], "Tema").then(CommandNode::argument("tema", &w).execute(ThemeCmd))).await;
    reg(ctx, "themes", "Menu Temas", o2, Command::new(&["themes".into(), "temas".into()], "Temas").execute(ThemesCmd)).await;
    reg(ctx, "font", "Fonte", o2, Command::new(&["font".into(), "fonte".into()], "Fonte").then(CommandNode::argument("fonte", &w).execute(FontCmd))).await;
    reg(ctx, "logo", "Logo TAB", o2, Command::new(&["logo".into(), "tablogo".into()], "Logo TAB").then(CommandNode::argument("logo", &w).execute(LogoCmd))).await;
    reg(ctx, "hud", "HUD", a, Command::new(&["hud".into()], "HUD").execute(HudCmd)).await;
    reg(ctx, "tps", "TPS", a, Command::new(&["tps".into()], "TPS").execute(TpsCmd)).await;
}
