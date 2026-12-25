use pumpkin_plugin_api::text::{RgbColor, TextComponent};
use serde::{Deserialize, Serialize};

pub mod glyph {
    pub const CROWN: &str = "♛";
    pub const SWORD: &str = "⚔";
    pub const SHIELD: &str = "🛡";
    pub const STAR: &str = "✦";
    pub const DIAMOND: &str = "◈";
    pub const ORNAMENT: &str = "❖";
    pub const SPARK: &str = "✧";
    pub const ARROW: &str = "›";
    pub const DOT: &str = "•";
    pub const BOLT: &str = "⚡";
    pub const CHECK: &str = "✔";
    pub const CROSS: &str = "✖";
    pub const WARN: &str = "⚠";
    pub const LOCK: &str = "🔒";
    pub const GHOST: &str = "👻";
    pub const SNOW: &str = "❄";
    pub const BLOOD: &str = "🩸";
    pub const FIRE: &str = "🔥";
    pub const GEAR: &str = "⚙";
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum PaletteTheme {
    #[default]
    ObsidianRoyal,   // Padrão: Escuro + Escarlate + Ouro + Roxo
    ScarletEclipse,  // Eclipse de Sangue: Escarlate intenso + Roxo escuro
    GildedShadow,    // Sombra Dourada: Ouro Real + Obsidiana + Escarlate
    AmethystBlood,   // Ametista & Sangue: Roxo Arcano + Rubi + Ouro pálido
    CrimsonAsh,      // Cinza Vulcânico + Carmesim + Ouro quente
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TextFont {
    #[default]
    SmallCaps,
    SerifBold,
    Runic,
    Clean,
}

#[derive(Debug, Clone, Copy)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
    pub const fn api(self) -> RgbColor {
        RgbColor { r: self.r, g: self.g, b: self.b }
    }
}

/// Cores fixas da marca SimpleSMP
pub const DARK_FRAME: Rgb = Rgb::new(72, 54, 92);
pub const SOFT_WHITE: Rgb = Rgb::new(244, 240, 248);
pub const MUTED_SLATE: Rgb = Rgb::new(158, 148, 172);
pub const ROYAL_GOLD: Rgb = Rgb::new(245, 196, 81);
pub const SCARLET: Rgb = Rgb::new(225, 29, 72);
pub const ARCANE_PURPLE: Rgb = Rgb::new(168, 85, 247);
pub const OK_GREEN: Rgb = Rgb::new(74, 222, 128);
pub const ERR_RED: Rgb = Rgb::new(255, 77, 106);

impl PaletteTheme {
    /// Retorna (Gradiente A, Gradiente B, Destaque Ouro, Frame Roxo/Escuro)
    pub const fn colors(self) -> (Rgb, Rgb, Rgb, Rgb) {
        match self {
            Self::ObsidianRoyal => (
                Rgb::new(225, 29, 72),   // Escarlate
                Rgb::new(157, 78, 221),  // Roxo Arcano
                Rgb::new(245, 196, 81),  // Ouro Real
                Rgb::new(88, 60, 114),   // Frame Escuro/Roxo
            ),
            Self::ScarletEclipse => (
                Rgb::new(255, 36, 76),
                Rgb::new(124, 18, 72),
                Rgb::new(255, 209, 102),
                Rgb::new(98, 26, 62),
            ),
            Self::GildedShadow => (
                Rgb::new(245, 196, 81),
                Rgb::new(225, 29, 72),
                Rgb::new(254, 240, 138),
                Rgb::new(92, 66, 48),
            ),
            Self::AmethystBlood => (
                Rgb::new(168, 85, 247),
                Rgb::new(225, 29, 72),
                Rgb::new(245, 208, 120),
                Rgb::new(88, 42, 128),
            ),
            Self::CrimsonAsh => (
                Rgb::new(239, 68, 68),
                Rgb::new(139, 92, 246),
                Rgb::new(251, 191, 36),
                Rgb::new(71, 61, 84),
            ),
        }
    }

    pub const fn glass_panes(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::ObsidianRoyal | Self::AmethystBlood => (
                "minecraft:yellow_stained_glass_pane",
                "minecraft:purple_stained_glass_pane",
                "minecraft:black_stained_glass_pane",
            ),
            Self::ScarletEclipse => (
                "minecraft:magenta_stained_glass_pane",
                "minecraft:red_stained_glass_pane",
                "minecraft:black_stained_glass_pane",
            ),
            Self::GildedShadow => (
                "minecraft:yellow_stained_glass_pane",
                "minecraft:orange_stained_glass_pane",
                "minecraft:black_stained_glass_pane",
            ),
            Self::CrimsonAsh => (
                "minecraft:red_stained_glass_pane",
                "minecraft:purple_stained_glass_pane",
                "minecraft:gray_stained_glass_pane",
            ),
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "obsidian" | "royal" | "simplesmp" | "padrao" => Some(Self::ObsidianRoyal),
            "eclipse" | "scarlet" | "escarlate" | "blood" => Some(Self::ScarletEclipse),
            "gold" | "ouro" | "gilded" => Some(Self::GildedShadow),
            "amethyst" | "roxo" | "purple" => Some(Self::AmethystBlood),
            "ash" | "crimson" | "carmesim" => Some(Self::CrimsonAsh),
            _ => None,
        }
    }
}

impl TextFont {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "smallcaps" | "caps" | "simple" => Some(Self::SmallCaps),
            "bold" | "serif" => Some(Self::SerifBold),
            "runic" | "gothic" => Some(Self::Runic),
            "clean" | "normal" => Some(Self::Clean),
            _ => None,
        }
    }
}

pub fn stylize(text: &str, font: TextFont) -> String {
    match font {
        TextFont::Clean => text.to_string(),
        TextFont::SmallCaps => text.chars().map(smallcap).collect(),
        TextFont::SerifBold => text.chars().map(serif_bold).collect(),
        TextFont::Runic => text.chars().map(runic).collect(),
    }
}

fn smallcap(c: char) -> char {
    match c.to_ascii_lowercase() {
        'a' => 'ᴀ', 'b' => 'ʙ', 'c' => 'ᴄ', 'd' => 'ᴅ', 'e' => 'ᴇ',
        'f' => 'ғ', 'g' => 'ɢ', 'h' => 'ʜ', 'i' => 'ɪ', 'j' => 'ᴊ',
        'k' => 'ᴋ', 'l' => 'ʟ', 'm' => 'ᴍ', 'n' => 'ɴ', 'o' => 'ᴏ',
        'p' => 'ᴘ', 'q' => 'ǫ', 'r' => 'ʀ', 's' => 's', 't' => 'ᴛ',
        'u' => 'ᴜ', 'v' => 'ᴠ', 'w' => 'ᴡ', 'x' => 'x', 'y' => 'ʏ',
        'z' => 'ᴢ',
        _ => c,
    }
}

fn serif_bold(c: char) -> char {
    match c {
        'A'..='Z' => char::from_u32(0x1D400 + (c as u32 - 'A' as u32)).unwrap_or(c),
        'a'..='z' => char::from_u32(0x1D41A + (c as u32 - 'a' as u32)).unwrap_or(c),
        '0'..='9' => char::from_u32(0x1D7CE + (c as u32 - '0' as u32)).unwrap_or(c),
        _ => c,
    }
}

fn runic(c: char) -> char {
    match c {
        'A'..='Z' => char::from_u32(0x1D56C + (c as u32 - 'A' as u32)).unwrap_or(c),
        'a'..='z' => char::from_u32(0x1D586 + (c as u32 - 'a' as u32)).unwrap_or(c),
        _ => c,
    }
}

#[inline]
pub fn txt(s: &str, color: Rgb, bold: bool) -> TextComponent {
    let c = TextComponent::text(s).color_rgb(color.api());
    if bold { c.bold(true) } else { c }
}

pub fn gradient(input: &str, theme: PaletteTheme, font: TextFont, bold: bool) -> TextComponent {
    shimmer(input, theme, font, bold, 0)
}

/// Gradiente vivo com pulso dourado percorrendo cada caractere.
pub fn shimmer(
    input: &str,
    theme: PaletteTheme,
    font: TextFont,
    bold: bool,
    phase: usize,
) -> TextComponent {
    let s = stylize(input, font);
    let chars: Vec<char> = s.chars().collect();
    let (a, b, gold, _) = theme.colors();
    let len = chars.len().max(1);
    let shift = (phase % 14) as f32 / 14.0;
    let mut root = TextComponent::text("");

    for (i, ch) in chars.iter().enumerate() {
        let pos = if len == 1 { 0.0 } else { i as f32 / (len - 1) as f32 };
        let w = ((pos + shift) % 1.0 - 0.5).abs() * 2.0;
        let r = (a.r as f32 + (b.r as f32 - a.r as f32) * w) as u8;
        let g = (a.g as f32 + (b.g as f32 - a.g as f32) * w) as u8;
        let bl = (a.b as f32 + (b.b as f32 - a.b as f32) * w) as u8;

        let color = if phase > 0 && (i + phase).is_multiple_of(len) {
            Rgb::new(
                ((r as u16 + gold.r as u16) / 2) as u8,
                ((g as u16 + gold.g as u16) / 2) as u8,
                ((bl as u16 + gold.b as u16) / 2) as u8,
            )
        } else {
            Rgb::new(r, g, bl)
        };
        let mut buf = [0u8; 4];
        root = root.add_child(txt(ch.encode_utf8(&mut buf), color, bold));
    }
    root
}

pub fn rank_tag(rank: &str, theme: PaletteTheme, font: TextFont) -> TextComponent {
    let st = stylize(rank, font);
    match rank.to_ascii_lowercase().as_str() {
        "viajante" => txt(&format!("◇ {st}"), Rgb::new(196, 189, 212), true),
        "iniciado" => txt(&format!("◈ {st}"), Rgb::new(226, 200, 255), true),
        "escarlate" => TextComponent::text("")
            .add_child(txt("✦ ", ROYAL_GOLD, true))
            .add_child(gradient(rank, PaletteTheme::ScarletEclipse, font, true)),
        "arcano" => TextComponent::text("")
            .add_child(txt("❖ ", ARCANE_PURPLE, true))
            .add_child(gradient(rank, PaletteTheme::AmethystBlood, font, true)),
        "soberano" => txt(&format!("♛ {st}"), ROYAL_GOLD, true),
        "imortal" => TextComponent::text("")
            .add_child(txt("⚔ ", SCARLET, true))
            .add_child(gradient(rank, PaletteTheme::GildedShadow, font, true)),
        "coroa real" => TextComponent::text("")
            .add_child(txt("♛ ", Rgb::new(254, 240, 138), true))
            .add_child(gradient(rank, PaletteTheme::ObsidianRoyal, font, true)),
        _ => gradient(rank, theme, font, true),
    }
}

pub fn clan_tag(tag: &str, font: TextFont) -> TextComponent {
    txt(&format!("[{}]", stylize(tag, font)), ROYAL_GOLD, true)
}

pub fn prefix(theme: PaletteTheme, font: TextFont, msg: &str) -> TextComponent {
    let (_, _, gold, frame) = theme.colors();
    TextComponent::text("")
        .add_child(txt("┃ ", frame, true))
        .add_child(gradient("SimpleSMP", theme, font, true))
        .add_child(txt(&format!(" {} ", glyph::ARROW), gold, true))
        .add_child(txt(msg, SOFT_WHITE, false))
}

pub fn toast(theme: PaletteTheme, font: TextFont, icon: &str, msg: &str) -> TextComponent {
    let (_, _, gold, frame) = theme.colors();
    TextComponent::text("")
        .add_child(txt(&format!("{icon} "), gold, true))
        .add_child(txt(&format!("{} ", glyph::ARROW), frame, true))
        .add_child(txt(&stylize(msg, font), SOFT_WHITE, true))
}

pub fn err_bar(msg: &str) -> TextComponent {
    TextComponent::text("")
        .add_child(txt(&format!("{} ", glyph::CROSS), ERR_RED, true))
        .add_child(txt(msg, Rgb::new(255, 200, 210), true))
}

pub fn card(theme: PaletteTheme, font: TextFont, title: &str, lines: &[&str]) -> TextComponent {
    let (_, _, gold, frame) = theme.colors();
    let mut root = TextComponent::text("\n")
        .add_child(txt("┌─── ", frame, true))
        .add_child(txt(&format!("{} ", glyph::DIAMOND), gold, true))
        .add_child(gradient(title, theme, font, true))
        .add_child(txt(&format!(" {}", glyph::DIAMOND), gold, true))
        .add_child(txt(" ───┐\n", frame, true));
    for line in lines {
        root = root
            .add_child(txt("│ ", frame, true))
            .add_child(txt(&format!("{} ", glyph::ARROW), gold, true))
            .add_child(txt(line, SOFT_WHITE, false))
            .add_child(TextComponent::text("\n"));
    }
    root.add_child(txt("└─────────────────────────┘", frame, true))
}
