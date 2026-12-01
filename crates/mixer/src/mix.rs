//! Volumen de cada sesión (doc 03 §1, decisión D14).
//!
//! Volumen = canal × (para Game y Chat) su lado del ChatMix, todo **lineal**:
//! un fader en 50 da 0,5, igual que el mezclador de volumen de Windows. Media y Aux no
//! los afecta el ChatMix. Canal en mute → 0. El ChatMix del DAC es solo un valor: es
//! aquí donde cobra sentido sobre el audio.

use crate::Channel;

/// Fader 0–100 → volumen lineal 0–1 (lo que pase de 100 cuenta como 100).
fn linear(level: u8) -> f32 {
    f32::from(level.min(100)) / 100.0
}

/// Nivel de un canal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChannelLevel {
    /// 0–100 (lo que pase de 100 cuenta como 100).
    pub level: u8,
    pub muted: bool,
}

impl Default for ChannelLevel {
    fn default() -> Self {
        Self {
            level: 100,
            muted: false,
        }
    }
}

/// Estado de la mezcla.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mix {
    pub game: ChannelLevel,
    pub chat: ChannelLevel,
    pub media: ChannelLevel,
    pub aux: ChannelLevel,
    /// Lado Game del ChatMix del DAC (0–100).
    pub chatmix_game: u8,
    /// Lado Chat del ChatMix del DAC (0–100).
    pub chatmix_chat: u8,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            game: ChannelLevel::default(),
            chat: ChannelLevel::default(),
            media: ChannelLevel::default(),
            aux: ChannelLevel::default(),
            chatmix_game: 100,
            chatmix_chat: 100,
        }
    }
}

impl Mix {
    pub fn channel(&self, channel: Channel) -> ChannelLevel {
        match channel {
            Channel::Game => self.game,
            Channel::Chat => self.chat,
            Channel::Media => self.media,
            Channel::Aux => self.aux,
        }
    }

    pub fn channel_mut(&mut self, channel: Channel) -> &mut ChannelLevel {
        match channel {
            Channel::Game => &mut self.game,
            Channel::Chat => &mut self.chat,
            Channel::Media => &mut self.media,
            Channel::Aux => &mut self.aux,
        }
    }

    /// Volumen (0–1) para `ISimpleAudioVolume::SetMasterVolume` de las sesiones de ese canal.
    pub fn volume(&self, channel: Channel) -> f32 {
        let c = self.channel(channel);
        if c.muted {
            return 0.0;
        }
        let chatmix = match channel {
            Channel::Game => linear(self.chatmix_game),
            Channel::Chat => linear(self.chatmix_chat),
            Channel::Media | Channel::Aux => 1.0,
        };
        linear(c.level) * chatmix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn por_defecto_todo_a_uno() {
        let m = Mix::default();
        for c in Channel::ALL {
            assert_eq!(m.volume(c), 1.0);
        }
    }

    #[test]
    fn lineal_como_windows() {
        let mut m = Mix::default();
        for (nivel, esperado) in [(0, 0.0), (25, 0.25), (50, 0.5), (100, 1.0), (200, 1.0)] {
            m.channel_mut(Channel::Media).level = nivel;
            assert_eq!(m.volume(Channel::Media), esperado, "nivel {nivel}");
        }
    }

    #[test]
    fn chatmix_solo_afecta_a_game_y_chat() {
        let m = Mix {
            chatmix_game: 50,
            chatmix_chat: 100,
            ..Mix::default()
        };
        assert_eq!(m.volume(Channel::Game), 0.5);
        assert_eq!(m.volume(Channel::Chat), 1.0);
        assert_eq!(m.volume(Channel::Media), 1.0);
        assert_eq!(m.volume(Channel::Aux), 1.0);
    }

    #[test]
    fn canal_por_chatmix_se_multiplican() {
        let mut m = Mix {
            chatmix_chat: 50,
            ..Mix::default()
        };
        m.channel_mut(Channel::Chat).level = 50;
        assert_eq!(m.volume(Channel::Chat), 0.25);
    }

    #[test]
    fn mute_es_cero() {
        let mut m = Mix::default();
        m.channel_mut(Channel::Media).muted = true;
        assert_eq!(m.volume(Channel::Media), 0.0);
    }

    #[test]
    fn extremo_del_chatmix_calla_el_otro_lado() {
        let m = Mix {
            chatmix_game: 100,
            chatmix_chat: 0,
            ..Mix::default()
        };
        assert_eq!(m.volume(Channel::Chat), 0.0);
        assert_eq!(m.volume(Channel::Game), 1.0);
    }
}
