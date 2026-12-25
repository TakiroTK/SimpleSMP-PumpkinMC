use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::SavedLoc;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum GuildRole {
    Member,
    Officer,
    Leader,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Guild {
    pub tag: String,
    pub name: String,
    pub leader: String,
    pub members: HashMap<String, GuildRole>,
    pub bank: u64,
    pub points: u64,
    pub base: Option<SavedLoc>,
    pub allies: HashSet<String>,
    pub rivals: HashSet<String>,
}

impl Default for Guild {
    fn default() -> Self {
        Self {
            tag: "CLAN".into(),
            name: "Clã".into(),
            leader: String::new(),
            members: HashMap::new(),
            bank: 0,
            points: 10,
            base: None,
            allies: HashSet::new(),
            rivals: HashSet::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Invite {
    pub guild_key: String,
    pub expires_at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GuildBook {
    pub guilds: HashMap<String, Guild>,
    pub member_of: HashMap<String, String>,
    #[serde(skip)]
    pub invites: HashMap<String, Invite>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl GuildBook {
    pub fn of(&self, player: &str) -> Option<&Guild> {
        let key = self.member_of.get(&player.to_ascii_lowercase())?;
        self.guilds.get(key)
    }

    pub fn of_mut(&mut self, player: &str) -> Option<&mut Guild> {
        let key = self.member_of.get(&player.to_ascii_lowercase())?.clone();
        self.guilds.get_mut(&key)
    }

    pub fn create(&mut self, leader: &str, tag: &str, name: &str) -> Result<String, String> {
        let lk = leader.to_ascii_lowercase();
        if self.member_of.contains_key(&lk) {
            return Err("Você já pertence a um clã! Use /clan sair.".into());
        }
        let clean = tag.trim().to_ascii_uppercase();
        if !(2..=5).contains(&clean.len()) || !clean.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("A TAG deve ter de 2 a 5 letras/números.".into());
        }
        let cname = name.trim();
        if !(3..=20).contains(&cname.chars().count()) {
            return Err("O nome deve ter de 3 a 20 caracteres.".into());
        }
        let gk = clean.to_ascii_lowercase();
        if self.guilds.contains_key(&gk) {
            return Err(format!("A tag [{clean}] já existe!"));
        }
        let mut members = HashMap::new();
        members.insert(lk.clone(), GuildRole::Leader);
        self.guilds.insert(
            gk.clone(),
            Guild {
                tag: clean.clone(),
                name: cname.to_string(),
                leader: leader.to_string(),
                members,
                ..Default::default()
            },
        );
        self.member_of.insert(lk, gk);
        Ok(clean)
    }

    pub fn invite(&mut self, inviter: &str, target: &str) -> Result<String, String> {
        let ik = inviter.to_ascii_lowercase();
        let tk = target.to_ascii_lowercase();
        if self.member_of.contains_key(&tk) {
            return Err(format!("{target} já está em um clã."));
        }
        let g = self.of(inviter).ok_or("Você não pertence a um clã.")?;
        if g.members.get(&ik).copied().unwrap_or(GuildRole::Member) == GuildRole::Member {
            return Err("Apenas Líder ou Oficial pode convidar.".into());
        }
        if g.members.len() >= 15 {
            return Err("Clã cheio (máx. 15 membros).".into());
        }
        let gk = g.tag.to_ascii_lowercase();
        let tag = g.tag.clone();
        self.invites.insert(tk, Invite { guild_key: gk, expires_at: now() + 90 });
        Ok(tag)
    }

    pub fn accept(&mut self, player: &str, tag: &str) -> Result<String, String> {
        let pk = player.to_ascii_lowercase();
        if self.member_of.contains_key(&pk) {
            return Err("Você já está em um clã.".into());
        }
        let inv = self.invites.remove(&pk).ok_or("Sem convite pendente.")?;
        if inv.expires_at < now() {
            return Err("Convite expirado.".into());
        }
        if inv.guild_key != tag.trim().to_ascii_lowercase() {
            return Err("Seu convite é de outro clã.".into());
        }
        let g = self.guilds.get_mut(&inv.guild_key).ok_or("Clã não existe mais.")?;
        if g.members.len() >= 15 {
            return Err("Clã cheio (máx. 15 membros).".into());
        }
        g.members.insert(pk.clone(), GuildRole::Member);
        let disp = g.tag.clone();
        self.member_of.insert(pk, inv.guild_key);
        Ok(disp)
    }

    pub fn leave(&mut self, player: &str) -> Result<(String, bool), String> {
        let pk = player.to_ascii_lowercase();
        let gk = self.member_of.get(&pk).cloned().ok_or("Sem clã.")?;
        let g = self.guilds.get_mut(&gk).ok_or("Clã inválido.")?;
        if g.members.get(&pk) == Some(&GuildRole::Leader) {
            if g.members.len() <= 1 {
                let tag = g.tag.clone();
                self.guilds.remove(&gk);
                self.member_of.remove(&pk);
                return Ok((tag, true));
            }
            return Err("Você é o Líder! Use /clan desfazer ou expulse membros antes.".into());
        }
        g.members.remove(&pk);
        let tag = g.tag.clone();
        self.member_of.remove(&pk);
        Ok((tag, false))
    }

    pub fn disband(&mut self, leader: &str) -> Result<(String, Vec<String>), String> {
        let lk = leader.to_ascii_lowercase();
        let gk = self.member_of.get(&lk).cloned().ok_or("Sem clã.")?;
        if self.guilds.get(&gk).and_then(|g| g.members.get(&lk)) != Some(&GuildRole::Leader) {
            return Err("Apenas o Líder pode desfazer o clã.".into());
        }
        let g = self.guilds.remove(&gk).ok_or("Clã inválido.")?;
        let mems: Vec<String> = g.members.into_keys().collect();
        for m in &mems {
            self.member_of.remove(m);
        }
        Ok((g.tag, mems))
    }

    pub fn top(&self, n: usize) -> Vec<&Guild> {
        let mut v: Vec<_> = self.guilds.values().collect();
        v.sort_by(|a, b| b.points.cmp(&a.points).then_with(|| b.bank.cmp(&a.bank)));
        v.truncate(n);
        v
    }

    pub fn prune(&mut self) {
        let t = now();
        self.invites.retain(|_, inv| inv.expires_at >= t);
    }
}
