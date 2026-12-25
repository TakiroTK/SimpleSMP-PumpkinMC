use pumpkin_plugin_api::{
    Player,
    common::GameMode,
    text::TextComponent,
    wit::pumpkin::plugin::status_effect::{StatusEffectInstance, StatusEffectType},
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::SavedLoc;
use crate::crypto;
use crate::palette::{self, OK_GREEN, PaletteTheme, ROYAL_GOLD, SCARLET, TextFont, glyph};

pub const AUTH_TIMEOUT_SECS: u64 = 90;
const MAX_AUDIT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStage {
    Unregistered,
    NeedPassword,
    Need2FA,
    Authenticated,
    QuarantinedForceOp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub name: String,
    pub pass_hash: String,
    pub pin_hash: Option<String>,
    pub recovery_hash: Option<String>,
    pub totp_secret: Option<Vec<u8>>,
    pub last_ip_hash: Option<String>,
    pub last_auth: u64,
    pub auto_login: bool,
    pub failed: u32,
    pub locked_until: u64,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            name: String::new(),
            pass_hash: String::new(),
            pin_hash: None,
            recovery_hash: None,
            totp_secret: None,
            last_ip_hash: None,
            last_auth: 0,
            auto_login: true,
            failed: 0,
            locked_until: 0,
        }
    }
}

#[derive(Debug)]
pub struct AuthGuard {
    pub accounts: HashMap<String, Account>,
    pub sessions: HashMap<String, AuthStage>,
    pub joined_at: HashMap<String, u64>,
    pub op_verified: HashSet<String>,
    pub lock_locs: HashMap<String, SavedLoc>,
    pub saved_gms: HashMap<String, GameMode>,
    pub trusted_ops: HashSet<String>,
    pub ip_salt: String,
    pub ttl_secs: u64,
}

impl Default for AuthGuard {
    fn default() -> Self {
        Self {
            accounts: HashMap::new(),
            sessions: HashMap::new(),
            joined_at: HashMap::new(),
            op_verified: HashSet::new(),
            lock_locs: HashMap::new(),
            saved_gms: HashMap::new(),
            trusted_ops: HashSet::new(),
            ip_salt: crypto::random_hex::<24>(),
            ttl_secs: 43_200,
        }
    }
}

pub fn check_password(user: &str, pass: &str) -> Result<(), String> {
    if pass.len() < 6 {
        return Err("A senha precisa ter pelo menos 6 caracteres.".into());
    }
    if pass.eq_ignore_ascii_case(user) {
        return Err("A senha não pode ser igual ao seu nick.".into());
    }
    let low = pass.to_ascii_lowercase();
    let weak = [
        "123456", "1234567", "12345678", "654321", "000000", "111111",
        "qwerty", "abcdef", "password", "senha123", "admin123", "minecraft", "simplesmp",
    ];
    if weak.contains(&low.as_str()) {
        return Err("Senha muito fraca! Escolha uma mais segura.".into());
    }
    Ok(())
}

pub fn check_pin(pin: &str) -> Result<(), String> {
    if pin.len() < 4 {
        return Err("O PIN 2FA precisa ter no mínimo 4 caracteres.".into());
    }
    let weak = ["0000", "1111", "1234", "4321", "123456"];
    if weak.contains(&pin) {
        return Err("PIN 2FA muito óbvio! Escolha outro.".into());
    }
    Ok(())
}

impl AuthGuard {
    pub fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    #[inline]
    pub fn is_authed(&self, name: &str) -> bool {
        matches!(self.sessions.get(&name.to_ascii_lowercase()), Some(AuthStage::Authenticated))
    }

    #[inline]
    pub fn stage(&self, name: &str) -> AuthStage {
        self.sessions.get(&name.to_ascii_lowercase()).copied().unwrap_or(AuthStage::NeedPassword)
    }

    #[inline]
    pub fn has_2fa(&self, name: &str) -> bool {
        self.accounts
            .get(&name.to_ascii_lowercase())
            .is_some_and(|a| a.pin_hash.is_some() || a.totp_secret.is_some())
    }

    pub fn secs_left(&self, name: &str) -> u64 {
        let now = Self::now();
        let joined = self.joined_at.get(&name.to_ascii_lowercase()).copied().unwrap_or(now);
        AUTH_TIMEOUT_SECS.saturating_sub(now.saturating_sub(joined))
    }

    pub fn begin(&mut self, name: &str, client_ip: Option<&str>, is_op: bool) -> (AuthStage, bool) {
        let k = name.to_ascii_lowercase();
        let now = Self::now();
        self.joined_at.insert(k.clone(), now);
        self.op_verified.remove(&k);

        if is_op && !self.trusted_ops.is_empty() && !self.trusted_ops.contains(&k) {
            self.sessions.insert(k, AuthStage::QuarantinedForceOp);
            return (AuthStage::QuarantinedForceOp, false);
        }

        let Some(acc) = self.accounts.get(&k) else {
            self.sessions.insert(k, AuthStage::Unregistered);
            return (AuthStage::Unregistered, false);
        };

        if acc.auto_login
            && let (Some(ip), Some(saved)) = (client_ip, &acc.last_ip_hash)
        {
            let cur = crypto::hmac_hex(&self.ip_salt, ip);
            if crypto::eq_const_time(cur.as_bytes(), saved.as_bytes())
                && now.saturating_sub(acc.last_auth) <= self.ttl_secs
            {
                let st = if is_op { AuthStage::Need2FA } else { AuthStage::Authenticated };
                self.sessions.insert(k, st);
                return (st, !is_op);
            }
        }

        self.sessions.insert(k, AuthStage::NeedPassword);
        (AuthStage::NeedPassword, false)
    }

    pub fn verify_pass(&mut self, name: &str, pass: &str, is_op: bool) -> Result<AuthStage, String> {
        let k = name.to_ascii_lowercase();
        let now = Self::now();
        let acc = self.accounts.get_mut(&k).ok_or("Conta não registrada! Use /register.")?;
        if acc.locked_until > now {
            return Err(format!("Conta bloqueada! Aguarde {}s.", acc.locked_until - now));
        }
        if !crypto::verify_secret(pass, &acc.pass_hash) {
            acc.failed += 1;
            if acc.failed >= 5 {
                acc.failed = 0;
                acc.locked_until = now + 60;
                return Err("5 tentativas erradas! Bloqueado por 60s.".into());
            }
            return Err(format!("Senha incorreta ({}/5).", acc.failed));
        }
        acc.failed = 0;
        acc.last_auth = now;
        let next = if is_op { AuthStage::Need2FA } else { AuthStage::Authenticated };
        self.sessions.insert(k, next);
        Ok(next)
    }

    pub fn setup_or_verify_2fa(&mut self, name: &str, token: &str) -> Result<Option<String>, String> {
        let k = name.to_ascii_lowercase();
        if self.stage(&k) != AuthStage::Need2FA {
            return Err("Você não está aguardando verificação 2FA.".into());
        }
        let acc = self.accounts.get_mut(&k).ok_or("Conta não encontrada.")?;

        if acc.pin_hash.is_none() && acc.totp_secret.is_none() {
            check_pin(token)?;
            let recovery = crypto::recovery_code();
            acc.pin_hash = Some(crypto::hash_secret(token)?);
            acc.recovery_hash = Some(crypto::hash_secret(&recovery)?);
            self.op_verified.insert(k.clone());
            self.sessions.insert(k, AuthStage::Authenticated);
            return Ok(Some(recovery));
        }

        let pin_ok = acc.pin_hash.as_deref().is_some_and(|h| crypto::verify_secret(token, h));
        let totp_ok = acc.totp_secret.as_deref().is_some_and(|s| crypto::verify_totp(s, token));
        let rec_ok = acc.recovery_hash.as_deref().is_some_and(|h| crypto::verify_secret(token, h));

        if pin_ok || totp_ok || rec_ok {
            self.op_verified.insert(k.clone());
            self.sessions.insert(k, AuthStage::Authenticated);
            Ok(None)
        } else {
            Err("Código 2FA / PIN inválido!".into())
        }
    }

    pub fn leave(&mut self, name: &str) {
        let k = name.to_ascii_lowercase();
        self.sessions.remove(&k);
        self.joined_at.remove(&k);
        self.op_verified.remove(&k);
        self.lock_locs.remove(&k);
        self.saved_gms.remove(&k);
    }
}

pub async fn apply_lock(player: &Player, stage: AuthStage, left: u64, has2fa: bool, theme: PaletteTheme, font: TextFont) {
    player.set_gamemode(GameMode::Adventure).await;
    player.set_movement_locked(true);
    player.add_effect(StatusEffectInstance {
        effect_type: StatusEffectType::Blindness,
        duration: 999_999,
        amplifier: 1,
        ambient: false,
        show_particles: false,
        show_icon: false,
    });
    player.add_effect(StatusEffectInstance {
        effect_type: StatusEffectType::Slowness,
        duration: 999_999,
        amplifier: 127,
        ambient: false,
        show_particles: false,
        show_icon: false,
    });
    show_auth_title(player, stage, left, has2fa, theme, font);
}

pub fn show_auth_title(player: &Player, stage: AuthStage, left: u64, has2fa: bool, theme: PaletteTheme, font: TextFont) {
    let eff = if matches!(stage, AuthStage::Need2FA | AuthStage::QuarantinedForceOp) {
        PaletteTheme::ScarletEclipse
    } else {
        theme
    };
    let title = TextComponent::text("")
        .add_child(palette::txt("❖ ", ROYAL_GOLD, true))
        .add_child(palette::gradient("SIMPLESMP", eff, font, true))
        .add_child(palette::txt(" ❖", ROYAL_GOLD, true));

    let sub = match stage {
        AuthStage::Unregistered => "Use: /register <senha> <confirmar>",
        AuthStage::NeedPassword => "Use: /login <senha>",
        AuthStage::Need2FA if has2fa => "OP Detectado! Confirme: /2fa <pin>",
        AuthStage::Need2FA => "OP Novo! Defina seu PIN: /2fa <novo_pin>",
        AuthStage::QuarantinedForceOp => "QUARENTENA: OP não autorizado no OpGuard!",
        AuthStage::Authenticated => "Acesso Liberado!",
    };
    let sub_color = if matches!(stage, AuthStage::Need2FA | AuthStage::QuarantinedForceOp) {
        SCARLET
    } else {
        ROYAL_GOLD
    };

    player.send_title_animation(5, 80, 10);
    player.show_title(title);
    player.show_subtitle(palette::txt(&palette::stylize(sub, font), sub_color, true));
    player.show_actionbar(palette::toast(eff, font, glyph::LOCK, &format!("{sub} ({left}s)")));
}

pub async fn release_lock(player: &Player, restore_gm: GameMode, theme: PaletteTheme, font: TextFont, auto_ip: bool) {
    player.set_movement_locked(false);
    player.remove_effect(StatusEffectType::Blindness);
    player.remove_effect(StatusEffectType::Slowness);
    player.set_gamemode(restore_gm).await;
    player.send_title_animation(5, 45, 15);
    player.show_title(palette::gradient("BEM-VINDO", theme, font, true));
    player.show_subtitle(palette::txt(
        if auto_ip { "Auto-Login confirmado!" } else { "Sessão autenticada com sucesso!" },
        OK_GREEN,
        true,
    ));
}

#[derive(Debug, Clone)]
pub struct AuditLog {
    pub actor: String,
    pub level: String,
    pub detail: String,
}

#[derive(Debug, Default)]
pub struct ChatShield {
    logs: VecDeque<AuditLog>,
    last_ms: HashMap<String, u128>,
    last_msg: HashMap<String, String>,
    strikes: HashMap<String, u32>,
}

impl ChatShield {
    fn now_ms() -> u128 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
    }

    pub fn audit(&mut self, actor: impl Into<String>, level: impl Into<String>, detail: impl Into<String>) {
        if self.logs.len() >= MAX_AUDIT {
            self.logs.pop_front();
        }
        self.logs.push_back(AuditLog {
            actor: actor.into(),
            level: level.into(),
            detail: detail.into(),
        });
    }

    pub fn recent(&self, n: usize) -> Vec<AuditLog> {
        self.logs.iter().rev().take(n).cloned().collect()
    }

    pub fn on_leave(&mut self, name: &str) {
        let k = name.to_ascii_lowercase();
        self.last_ms.remove(&k);
        self.last_msg.remove(&k);
        self.strikes.remove(&k);
    }

    pub fn check_chat(&mut self, name: &str, msg: &str, slow_secs: u64) -> Result<(), String> {
        let k = name.to_ascii_lowercase();
        let trimmed = msg.trim();
        if trimmed.is_empty() {
            return Err("Mensagem vazia.".into());
        }
        if trimmed.chars().count() > 220 {
            return Err("Máximo de 220 caracteres por mensagem.".into());
        }
        let now = Self::now_ms();
        let gap = slow_secs.max(1) as u128 * 900;
        if let Some(&prev) = self.last_ms.get(&k)
            && now.saturating_sub(prev) < gap
        {
            let overflow = {
                let st = self.strikes.entry(k.clone()).or_insert(0);
                *st += 1;
                if *st >= 6 {
                    *st = 0;
                    true
                } else {
                    false
                }
            };
            if overflow {
                self.audit(name, "MEDIO", "Flood no chat");
            }
            let wait = (gap.saturating_sub(now.saturating_sub(prev)) as f64) / 1000.0;
            return Err(format!("Aguarde {wait:.1}s para falar novamente."));
        }
        let norm = trimmed.to_ascii_lowercase();
        if self.last_msg.get(&k) == Some(&norm) && norm.len() >= 6 {
            return Err("Não repita a mesma mensagem!".into());
        }
        let letters: Vec<char> = trimmed.chars().filter(|c| c.is_alphabetic()).collect();
        if letters.len() >= 10 && letters.iter().filter(|c| c.is_uppercase()).count() * 100 / letters.len() >= 85 {
            return Err("Evite escrever tudo em MAIÚSCULAS.".into());
        }
        let compact = norm.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        if compact.contains("http://") || compact.contains("https://") || compact.contains("www.") ||
            compact.matches('.').count() >= 3 && compact.contains(".com")
        {
            self.audit(name, "MEDIO", "Possível link suspeito no chat");
            return Err("Links externos estão bloqueados.".into());
        }
        if trimmed.chars().count() >= 12 {
            let mut run = 1usize;
            let mut max_run = 1usize;
            let mut previous: Option<char> = None;
            for c in trimmed.chars() {
                if previous == Some(c) { run += 1; max_run = max_run.max(run); }
                else { run = 1; previous = Some(c); }
            }
            if max_run >= 8 {
                self.audit(name, "MEDIO", "Flood por caracteres repetidos");
                return Err("Não use caracteres repetidos em excesso.".into());
            }
        }
        self.last_ms.insert(k.clone(), now);
        self.last_msg.insert(k.clone(), norm);
        self.strikes.remove(&k);
        Ok(())
    }
}
