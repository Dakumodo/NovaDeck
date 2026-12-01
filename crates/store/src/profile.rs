//! Un perfil (decisión de Jose, 2026-11-30): sliders de apps, volumen del micro,
//! Stream Mix, preset de EQ en uso y curva personalizada.
//!
//! No guarda: ChatMix ni master de auriculares (manda el DAC), ni el resto de ajustes
//! del aparato (los recuerda el propio DAC).

use std::fmt::Write as _;

use mixer::{Channel, ChannelLevel, Mix};
use protocol::values::{EqLevel, EqPreset, MicVolume, StreamMix};
use protocol::{Setting, StateDump, eq_sequence};

use crate::ini::{Section, boolean, number, yes_no};

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    /// Sliders de la mezcla por app, en el orden de [`Channel::ALL`].
    pub channels: [ChannelLevel; 4],
    pub mic_volume: MicVolume,
    pub stream_mix: StreamMix,
    /// Preset en uso.
    pub eq_preset: EqPreset,
    /// Curva del preset CUSTOM EQ, se use o no ahora mismo. `None` = desconocida: nunca
    /// se envía al DAC (no se pisa la curva que tenga guardada).
    pub eq_custom: Option<[EqLevel; 10]>,
}

fn channel_key(c: Channel) -> &'static str {
    match c {
        Channel::Game => "game",
        Channel::Chat => "chat",
        Channel::Media => "media",
        Channel::Aux => "aux",
    }
}

fn index(c: Channel) -> usize {
    Channel::ALL.iter().position(|&x| x == c).unwrap_or(0)
}

impl Profile {
    /// Perfil con valores por defecto: canales a 100, micro 10, Stream Mix 100,
    /// preset FLAT y curva personalizada desconocida.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            channels: [ChannelLevel::default(); 4],
            mic_volume: MicVolume::clamped(10),
            stream_mix: StreamMix::new(100, 100, 100),
            eq_preset: EqPreset::clamped(0),
            eq_custom: None,
        }
    }

    /// Perfil con lo que tiene ahora el DAC. Las bandas del dump son siempre la curva
    /// CUSTOM, sea cual sea el preset en uso (Jose, 2026-12-01; doc 02 §4.11).
    pub fn from_state(name: impl Into<String>, state: &StateDump) -> Self {
        let mut p = Self::new(name);
        p.mic_volume = state.mic_volume;
        p.stream_mix = state.stream_mix;
        p.eq_preset = state.eq_preset;
        p.eq_custom = Some(state.eq_bands);
        p
    }

    pub fn channel(&self, c: Channel) -> ChannelLevel {
        self.channels[index(c)]
    }

    pub fn channel_mut(&mut self, c: Channel) -> &mut ChannelLevel {
        &mut self.channels[index(c)]
    }

    /// Copia los sliders a la mezcla; el ChatMix de `mix` no se toca.
    pub fn apply_to(&self, mix: &mut Mix) {
        for c in Channel::ALL {
            *mix.channel_mut(c) = self.channel(c);
        }
    }

    /// Escrituras al DAC para aplicar el perfil: curva personalizada (si se conoce) antes
    /// que el preset (doc 02 §4.10), micro y Stream Mix.
    pub fn dac_settings(&self) -> Vec<Setting> {
        let mut v = match self.eq_custom {
            Some(bands) => eq_sequence(bands, self.eq_preset).to_vec(),
            None => vec![Setting::EqPreset(self.eq_preset)],
        };
        v.push(Setting::MicVolume(self.mic_volume));
        v.push(Setting::StreamMix(self.stream_mix));
        v
    }

    /// Lee las claves de una sección `[perfil <nombre>]`. Lo que falte o sea inválido
    /// queda con el valor por defecto; lo que esté fuera de escalera se ajusta.
    pub(crate) fn from_section(name: &str, section: &Section<'_>) -> Self {
        let mut p = Self::new(name);
        for c in Channel::ALL {
            let key = channel_key(c);
            let ch = p.channel_mut(c);
            if let Some(n) = section.get(key).and_then(number) {
                ch.level = n.min(100);
            }
            if let Some(m) = section.get(&format!("{key}_mute")).and_then(boolean) {
                ch.muted = m;
            }
        }
        if let Some(n) = section.get("micro").and_then(number) {
            p.mic_volume = MicVolume::clamped(n);
        }
        let s = p.stream_mix;
        let level = |key: &str, default: u8| section.get(key).and_then(number).unwrap_or(default);
        p.stream_mix = StreamMix::new(
            level("stream_main", s.main()),
            level("stream_aux", s.aux()),
            level("stream_mic", s.mic()),
        );
        if let Some(preset) = section
            .get("eq_preset")
            .and_then(number)
            .and_then(EqPreset::new)
        {
            p.eq_preset = preset;
        }
        if let Some(text) = section.get("eq_personalizada") {
            let values: Vec<Option<u8>> = text.split_whitespace().map(number).collect();
            // Solo se acepta una curva completa y válida: una a medias no se envía al DAC.
            if values.len() == 10 && values.iter().all(Option::is_some) {
                let mut bands = [EqLevel::FLAT; 10];
                for (slot, v) in bands.iter_mut().zip(values.into_iter().flatten()) {
                    *slot = EqLevel::clamped(v);
                }
                p.eq_custom = Some(bands);
            }
        }
        p
    }

    /// Escribe la sección completa, cabecera incluida.
    pub(crate) fn write_section(&self, out: &mut String) {
        let _ = writeln!(out, "[perfil {}]", self.name);
        for c in Channel::ALL {
            let ch = self.channel(c);
            let key = channel_key(c);
            let _ = writeln!(out, "{key} = {}", ch.level);
            let _ = writeln!(out, "{key}_mute = {}", yes_no(ch.muted));
        }
        let _ = writeln!(out, "micro = {}", self.mic_volume.get());
        let _ = writeln!(out, "stream_main = {}", self.stream_mix.main());
        let _ = writeln!(out, "stream_aux = {}", self.stream_mix.aux());
        let _ = writeln!(out, "stream_mic = {}", self.stream_mix.mic());
        // El comentario va en su propia línea: los valores no admiten comentarios al final.
        let _ = writeln!(out, "# preset: {}", self.eq_preset.name());
        let _ = writeln!(out, "eq_preset = {}", self.eq_preset.get());
        if let Some(custom) = self.eq_custom {
            let bands: Vec<String> = custom.iter().map(|b| b.get().to_string()).collect();
            let _ = writeln!(out, "eq_personalizada = {}", bands.join(" "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ini::parse;

    #[test]
    fn ida_y_vuelta() {
        let mut p = Profile::new("Juego");
        p.channel_mut(Channel::Chat).level = 55;
        p.channel_mut(Channel::Media).muted = true;
        p.mic_volume = MicVolume::clamped(4);
        p.stream_mix = StreamMix::new(80, 45, 100);
        p.eq_preset = EqPreset::CUSTOM;
        let mut custom = [EqLevel::FLAT; 10];
        custom[1] = EqLevel::clamped(26);
        p.eq_custom = Some(custom);
        let mut text = String::new();
        p.write_section(&mut text);
        let s = parse(&text);
        assert_eq!(s[1].name, "perfil Juego");
        assert_eq!(Profile::from_section("Juego", &s[1]), p);
    }

    #[test]
    fn valores_fuera_de_escalera_se_ajustan() {
        let text = "[p]\ngame = 300\nmicro = 0\nstream_main = 42\nstream_aux = 101\n\
                    eq_preset = 99\neq_personalizada = 45 -3 20 20 20 20 20 20 20 20\n";
        let s = parse(text);
        let p = Profile::from_section("p", &s[1]);
        assert_eq!(p.channel(Channel::Game).level, 100);
        assert_eq!(p.mic_volume.get(), 1);
        assert_eq!(p.stream_mix.main(), 40);
        assert_eq!(p.stream_mix.aux(), 100);
        assert_eq!(p.eq_preset.get(), 0); // preset inválido → por defecto
        let bands: Vec<u8> = p.eq_custom.unwrap().iter().map(|b| b.get()).collect();
        assert_eq!(bands, [40, 0, 20, 20, 20, 20, 20, 20, 20, 20]);
    }

    fn state_con_preset(preset: u8) -> StateDump {
        let mut b = vec![6, 0x20, 0, 29, 2, 0, preset];
        b.extend([20, 26, 21, 21, 21, 20, 20, 29, 19, 23]);
        b.extend([7, 0, 2, 100, 58, 80, 0, 45, 100]);
        b.resize(protocol::consts::PACKET_LEN, 0);
        StateDump::parse(&b).unwrap()
    }

    #[test]
    fn las_bandas_del_dump_son_la_curva_custom_con_cualquier_preset() {
        let p = Profile::from_state("x", &state_con_preset(12));
        assert_eq!(p.eq_preset.get(), 12);
        assert_eq!(p.eq_custom.unwrap()[1].get(), 26);
    }

    #[test]
    fn aplicar_no_toca_el_chatmix() {
        let mut p = Profile::new("x");
        p.channel_mut(Channel::Game).level = 30;
        let mut mix = Mix {
            chatmix_game: 58,
            ..Mix::default()
        };
        p.apply_to(&mut mix);
        assert_eq!(mix.game.level, 30);
        assert_eq!(mix.chatmix_game, 58);
    }

    #[test]
    fn curva_incompleta_o_ausente_queda_desconocida() {
        for text in ["[p]\neq_personalizada = 20 20 x\n", "[p]\nmicro = 3\n"] {
            let s = parse(text);
            assert_eq!(Profile::from_section("p", &s[1]).eq_custom, None, "{text}");
        }
    }

    #[test]
    fn curva_desconocida_no_se_envia_al_dac() {
        let p = Profile::new("x");
        assert_eq!(
            p.dac_settings(),
            [
                Setting::EqPreset(p.eq_preset),
                Setting::MicVolume(p.mic_volume),
                Setting::StreamMix(p.stream_mix),
            ]
        );
    }

    #[test]
    fn escrituras_al_dac_en_orden() {
        let mut p = Profile::new("x");
        p.eq_custom = Some([EqLevel::FLAT; 10]);
        let s = p.dac_settings();
        assert_eq!(s.len(), 13);
        assert!(matches!(s[0], Setting::EqBand { .. }));
        assert_eq!(s[10], Setting::EqPreset(p.eq_preset));
        assert_eq!(s[11], Setting::MicVolume(p.mic_volume));
        assert_eq!(s[12], Setting::StreamMix(p.stream_mix));
    }
}
