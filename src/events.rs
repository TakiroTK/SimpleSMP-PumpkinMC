#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Prep,
    Grace,
    Active,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Prep => "PREPARAÇÃO",
            Self::Grace => "PAZ",
            Self::Active => "ATIVO",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Eclipse,
    Bloodmoon,
    War,
    Mining,
    Harvest,
    Arena,
    Custom,
}

#[derive(Debug, Clone)]
pub struct RunningEvent {
    pub kind: EventKind,
    pub name: String,
    pub phase: Phase,
    pub secs_left: u64,
    pub grace_secs: u64,
    pub active_secs: u64,
    pub multiplier: u64,
}

pub enum EventNotice {
    Tick(u64, String, EventKind),
    Phase(Phase, String, EventKind),
    Ended(String),
}

#[derive(Debug, Default)]
pub struct EventEngine {
    pub current: Option<RunningEvent>,
}

pub fn mmss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

impl EventEngine {
    pub fn start(&mut self, preset: &str, custom_secs: Option<u64>) -> RunningEvent {
        let ev = match preset.to_ascii_lowercase().as_str() {
            "eclipse" => RunningEvent {
                kind: EventKind::Eclipse,
                name: "ECLIPSE ESCARLATE".into(),
                phase: Phase::Active,
                secs_left: custom_secs.unwrap_or(600).max(30),
                grace_secs: 0,
                active_secs: custom_secs.unwrap_or(600).max(30),
                multiplier: 2,
            },
            "lua" | "bloodmoon" => RunningEvent {
                kind: EventKind::Bloodmoon,
                name: "LUA DE SANGUE".into(),
                phase: Phase::Active,
                secs_left: custom_secs.unwrap_or(600).max(30),
                grace_secs: 0,
                active_secs: custom_secs.unwrap_or(600).max(30),
                multiplier: 2,
            },
            "guerra" | "war" => RunningEvent {
                kind: EventKind::War,
                name: "GUERRA DE CLÃS".into(),
                phase: Phase::Prep,
                secs_left: 30,
                grace_secs: 60,
                active_secs: custom_secs.unwrap_or(480).max(60),
                multiplier: 2,
            },
            "mineracao" | "mine" => RunningEvent {
                kind: EventKind::Mining,
                name: "FEBRE DA MINERAÇÃO".into(),
                phase: Phase::Active,
                secs_left: custom_secs.unwrap_or(420).max(30),
                grace_secs: 0,
                active_secs: custom_secs.unwrap_or(420).max(30),
                multiplier: 2,
            },
            "colheita" | "farm" => RunningEvent {
                kind: EventKind::Harvest,
                name: "COLHEITA REAL".into(),
                phase: Phase::Active,
                secs_left: custom_secs.unwrap_or(420).max(30),
                grace_secs: 0,
                active_secs: custom_secs.unwrap_or(420).max(30),
                multiplier: 2,
            },
            "torneio" | "arena" => RunningEvent {
                kind: EventKind::Arena,
                name: "TORNEIO DA COROA".into(),
                phase: Phase::Prep,
                secs_left: 30,
                grace_secs: 10,
                active_secs: custom_secs.unwrap_or(300).max(60),
                multiplier: 1,
            },
            other => RunningEvent {
                kind: EventKind::Custom,
                name: other.trim().to_ascii_uppercase(),
                phase: Phase::Prep,
                secs_left: 20,
                grace_secs: 0,
                active_secs: custom_secs.unwrap_or(300).max(30),
                multiplier: 2,
            },
        };
        self.current = Some(ev.clone());
        ev
    }

    pub fn stop(&mut self) -> Option<String> {
        self.current.take().map(|e| e.name)
    }

    pub fn advance(&mut self) -> Option<EventNotice> {
        let ev = self.current.as_mut()?;
        match ev.phase {
            Phase::Prep => {
                if ev.grace_secs > 0 {
                    ev.phase = Phase::Grace;
                    ev.secs_left = ev.grace_secs;
                } else {
                    ev.phase = Phase::Active;
                    ev.secs_left = ev.active_secs;
                }
                Some(EventNotice::Phase(ev.phase, ev.name.clone(), ev.kind))
            }
            Phase::Grace => {
                ev.phase = Phase::Active;
                ev.secs_left = ev.active_secs;
                Some(EventNotice::Phase(ev.phase, ev.name.clone(), ev.kind))
            }
            Phase::Active => {
                let n = ev.name.clone();
                self.current = None;
                Some(EventNotice::Ended(n))
            }
        }
    }

    pub fn tick(&mut self) -> Option<EventNotice> {
        let ev = self.current.as_mut()?;
        if ev.secs_left > 1 {
            ev.secs_left -= 1;
            if matches!(ev.secs_left, 60 | 30 | 15 | 10 | 5 | 4 | 3 | 2 | 1) {
                return Some(EventNotice::Tick(ev.secs_left, ev.name.clone(), ev.kind));
            }
            return None;
        }
        self.advance()
    }

    pub fn multiplier_for(&self, category: &str) -> u64 {
        let Some(ev) = &self.current else { return 1; };
        if ev.phase != Phase::Active {
            return 1;
        }
        match ev.kind {
            EventKind::Mining => if category == "minerio" || category == "netherite" { ev.multiplier } else { 1 },
            EventKind::Harvest => if category == "colheita" { ev.multiplier } else { 1 },
            _ => ev.multiplier.max(1),
        }
    }

    pub fn is_eclipse_or_blood(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|e| matches!(e.kind, EventKind::Eclipse | EventKind::Bloodmoon | EventKind::War))
    }

    pub fn chip(&self) -> Option<String> {
        let ev = self.current.as_ref()?;
        let icon = match ev.kind {
            EventKind::Eclipse | EventKind::Bloodmoon => "🩸",
            EventKind::Mining => "⛏",
            EventKind::Harvest => "🌱",
            _ => "⚔",
        };
        let m = if ev.phase == Phase::Active && ev.multiplier > 1 {
            format!(" {}x", ev.multiplier)
        } else {
            String::new()
        };
        Some(format!("{icon} {}{m}", mmss(ev.secs_left)))
    }

    pub fn banner(&self) -> Option<String> {
        let ev = self.current.as_ref()?;
        let m = if ev.phase == Phase::Active && ev.multiplier > 1 {
            format!(" • {}x XP/RUBIS", ev.multiplier)
        } else {
            String::new()
        };
        Some(format!("❖ {} • {} • {}{m}", ev.name, ev.phase.label(), mmss(ev.secs_left)))
    }
}
