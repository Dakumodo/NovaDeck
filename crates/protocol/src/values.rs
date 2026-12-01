//! Valores que acepta el DAC, con sus rangos y escaleras (doc 02 §2–5).
//!
//! Cada tipo solo se puede construir con un valor que el aparato acepta:
//! - `new` / `from_raw` / `exact` **validan** (para lo que llega del DAC);
//! - `clamped` / `from_pair` / `StreamMix::new` **ajustan** (perfiles viejos o editados a mano).
//!
//! La lógica trabaja siempre en **raw**. Los porcentajes son solo para mostrar y se
//! calculan con enteros, redondeando .5 hacia arriba.

/// Porcentaje entero `n/d` redondeando .5 hacia arriba.
const fn percent(n: u32, d: u32) -> u8 {
    ((n * 100 + d / 2) / d) as u8
}

/// Entero en `MIN..=MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ranged<const MIN: u8, const MAX: u8>(u8);

impl<const MIN: u8, const MAX: u8> Ranged<MIN, MAX> {
    /// `None` si `raw` está fuera de rango.
    pub fn new(raw: u8) -> Option<Self> {
        (MIN..=MAX).contains(&raw).then_some(Self(raw))
    }

    /// Ajusta `raw` al rango.
    pub fn clamped(raw: u8) -> Self {
        Self(raw.clamp(MIN, MAX))
    }

    /// Valor raw tal como lo usa el DAC.
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Volumen de micro, 1–10.
pub type MicVolume = Ranged<1, 10>;
/// Brillo del LED del micro, 1–10.
pub type MicLed = Ranged<1, 10>;
/// Brillo de la pantalla del DAC, 1–10.
pub type ScreenBrightness = Ranged<1, 10>;
/// Número de banda del EQ, 1–10 (ver [`EQ_BAND_HZ`]).
pub type EqBandIndex = Ranged<1, 10>;
/// Nivel de transparencia, 0–10.
pub type Transparency = Ranged<0, 10>;

// ---------------------------------------------------------------- volumen auriculares

/// Volumen de auriculares: raw 0–56 **invertido** (0 = 100 %, 56 = 0 %), 57 escalones.
/// La UI debe moverse en raw (doc 02 §4.2).
pub type HeadphoneVolume = Ranged<0, 56>;

impl Ranged<0, 56> {
    /// Número de escalones distintos.
    pub const STEPS: u8 = 57;
    /// El escalón más bajo (0 %; raw 56, la escala va invertida).
    pub const MIN: Self = Self(56);

    /// Un escalón más alto (raw − 1).
    pub fn louder(self) -> Self {
        Self(self.0.saturating_sub(1))
    }

    /// Un escalón más bajo (raw + 1).
    pub fn quieter(self) -> Self {
        Self((self.0 + 1).min(56))
    }

    /// Porcentaje para mostrar.
    pub const fn percent(self) -> u8 {
        percent((56 - self.0) as u32, 56)
    }
}

// ---------------------------------------------------------------- batería

/// Batería raw 0–8 (headset o base).
pub type Battery = Ranged<0, 8>;

impl Ranged<0, 8> {
    /// Raw a partir del cual (inclusive) se avisa de batería baja (~12 %).
    pub const LOW_RAW: u8 = 1;

    /// Porcentaje para mostrar.
    pub const fn percent(self) -> u8 {
        percent(self.0 as u32, 8)
    }

    /// ¿Hay que avisar de batería baja? Se decide en raw, no en porcentaje.
    pub const fn is_low(self) -> bool {
        self.0 <= Self::LOW_RAW
    }
}

// ---------------------------------------------------------------- tiempos

/// Tiempo de auto-apagado o de atenuar pantalla, raw 0–6.
pub type Timeout = Ranged<0, 6>;

const TIMEOUT_MINUTES: [u8; 7] = [0, 1, 5, 10, 15, 30, 60];

impl Ranged<0, 6> {
    /// Minutos; `None` = desactivado.
    pub const fn minutes(self) -> Option<u8> {
        match self.0 {
            0 => None,
            n => Some(TIMEOUT_MINUTES[n as usize]),
        }
    }
}

// ---------------------------------------------------------------- EQ

/// Frecuencias de las bandas 1–10, en Hz.
pub const EQ_BAND_HZ: [u16; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Nivel de una banda, raw 0–40; dB = (raw − 20) / 2.
pub type EqLevel = Ranged<0, 40>;

impl Ranged<0, 40> {
    /// 0 dB.
    pub const FLAT: Self = Self(20);

    /// Ganancia en dB (−10 a +10, pasos de 0,5).
    pub fn db(self) -> f32 {
        (f32::from(self.0) - 20.0) / 2.0
    }

    /// Nivel más cercano a `db`, ajustado a ±10 dB. `NaN` → 0 dB.
    pub fn from_db(db: f32) -> Self {
        if db.is_nan() {
            return Self::FLAT;
        }
        Self((db * 2.0 + 20.0).round().clamp(0.0, 40.0) as u8)
    }
}

/// Preset de EQ, 0–18.
pub type EqPreset = Ranged<0, 18>;

/// Nombres de los presets tal como los escribe la pantalla del DAC (verificado por Jose,
/// 2026-11-30: "COD MODER WARFARE II" es literal, no una errata nuestra).
pub const EQ_PRESET_NAMES: [&str; 19] = [
    "FLAT",
    "BASS BOOST",
    "FOCUS",
    "SMILEY",
    "CUSTOM EQ",
    "APEX LEGENDS",
    "BALDUR'S GATE 3",
    "COD MODER WARFARE II",
    "COD WARZONE 2",
    "DESTINY 2",
    "DIABLO IV",
    "FORTNITE",
    "FPS FOOTSTEPS",
    "GTA V",
    "MINECRAFT",
    "OVERWATCH 2",
    "PLAYER UNKNOWN BATTLEGROUND",
    "RAINBOW SIX SIEGE",
    "ROCKET LEAGUE",
];

impl Ranged<0, 18> {
    /// Preset "CUSTOM EQ".
    pub const CUSTOM: Self = Self(4);

    /// Nombre del preset.
    pub const fn name(self) -> &'static str {
        EQ_PRESET_NAMES[self.0 as usize]
    }
}

// ---------------------------------------------------------------- enumerados

macro_rules! raw_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $raw:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            /// `None` si `raw` no es un valor conocido.
            pub const fn from_raw(raw: u8) -> Option<Self> {
                match raw {
                    $($raw => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Valor raw tal como lo usa el DAC.
            pub const fn raw(self) -> u8 {
                match self {
                    $(Self::$variant => $raw),+
                }
            }
        }
    };
}

raw_enum!(
    /// Ganancia de salida.
    Gain { Low = 1, High = 2 }
);
raw_enum!(
    /// Sidetone (retorno del micro).
    Sidetone { Off = 0, Low = 1, Medium = 2, High = 3 }
);
raw_enum!(
    /// Salida de línea.
    LineOut { Speakers = 1, Stream = 2 }
);
raw_enum!(
    /// Atenuación automática al entrar una llamada Bluetooth.
    BtAutoMute { Off = 0, Minus12Db = 1, Mute = 2 }
);
raw_enum!(
    /// Modo ambiente del headset.
    AmbientMode { Off = 0, Transparency = 1, Anc = 2 }
);
raw_enum!(
    /// Modo inalámbrico. Al cambiarlo el headset se reconecta.
    WirelessMode { Speed = 0, Range = 1 }
);
raw_enum!(
    /// Pantalla de inicio del DAC.
    HomeScreen { Detailed = 0, Simple = 1 }
);

// ---------------------------------------------------------------- ChatMix

/// Los 13 topes de un lado del ChatMix: `n * 100 / 12` → 0 8 16 25 … 91 100.
pub const CHATMIX_LADDER: [u8; 13] = {
    let mut ladder = [0u8; 13];
    let mut n = 0;
    while n < 13 {
        ladder[n] = (n * 100 / 12) as u8;
        n += 1;
    }
    ladder
};

/// ChatMix como **índice** de sus 25 estados (doc 02 §4.3).
///
/// - Índice 0 = `(game 100, chat 0)` (todo Game).
/// - Índices 0–12: game en 100, chat subiendo por la escalera.
/// - Índice 12 = centro `(100, 100)`.
/// - Índices 12–24: chat en 100, game bajando; índice 24 = `(0, 100)` (todo Chat).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChatMix(u8);

impl ChatMix {
    /// Número de estados distintos.
    pub const STATES: u8 = 25;
    /// Centro `(100, 100)`.
    pub const CENTER: Self = Self(12);
    /// Último índice.
    pub const MAX_INDEX: u8 = 24;

    /// `None` si `index > 24`.
    pub fn from_index(index: u8) -> Option<Self> {
        (index <= Self::MAX_INDEX).then_some(Self(index))
    }

    /// Índice 0–24.
    pub const fn index(self) -> u8 {
        self.0
    }

    /// Valor del lado Game (0–100).
    pub const fn game(self) -> u8 {
        if self.0 <= 12 {
            100
        } else {
            CHATMIX_LADDER[(24 - self.0) as usize]
        }
    }

    /// Valor del lado Chat (0–100).
    pub const fn chat(self) -> u8 {
        if self.0 <= 12 {
            CHATMIX_LADDER[self.0 as usize]
        } else {
            100
        }
    }

    /// Estado más cercano a un par cualquiera: el lado menor se ajusta al tope más
    /// cercano y el otro queda en 100. Para perfiles; lo que llega del DAC usa
    /// [`from_pair_exact`](Self::from_pair_exact).
    pub fn from_pair(game: u8, chat: u8) -> Self {
        if game >= chat {
            Self(nearest_step(chat))
        } else {
            Self(Self::MAX_INDEX - nearest_step(game))
        }
    }

    /// `None` si el par no es exactamente uno de los 25 estados.
    pub fn from_pair_exact(game: u8, chat: u8) -> Option<Self> {
        let mix = Self::from_pair(game, chat);
        (mix.game() == game && mix.chat() == chat).then_some(mix)
    }
}

/// Índice del tope más cercano; en empate, el menor.
fn nearest_step(value: u8) -> u8 {
    let mut best = 0;
    for (i, step) in CHATMIX_LADDER.iter().enumerate() {
        if step.abs_diff(value) < CHATMIX_LADDER[best].abs_diff(value) {
            best = i;
        }
    }
    best as u8
}

// ---------------------------------------------------------------- Stream Mix

/// Ajusta un nivel de Stream Mix al múltiplo de 5 más cercano (máximo 100).
pub fn snap_stream_level(value: u8) -> u8 {
    (value.min(100) + 2) / 5 * 5
}

/// Los tres faders del Stream Mix. Siempre se envían juntos: mandar uno solo resetea
/// los otros dos (doc 02 §4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StreamMix {
    main: u8,
    aux: u8,
    mic: u8,
}

impl StreamMix {
    /// Ajusta cada nivel a múltiplo de 5 (máximo 100).
    pub fn new(main: u8, aux: u8, mic: u8) -> Self {
        Self {
            main: snap_stream_level(main),
            aux: snap_stream_level(aux),
            mic: snap_stream_level(mic),
        }
    }

    /// `None` si algún nivel no es un múltiplo de 5 ≤ 100.
    pub fn exact(main: u8, aux: u8, mic: u8) -> Option<Self> {
        let mix = Self::new(main, aux, mic);
        (mix.main == main && mix.aux == aux && mix.mic == mic).then_some(mix)
    }

    pub const fn main(self) -> u8 {
        self.main
    }

    pub const fn aux(self) -> u8 {
        self.aux
    }

    pub const fn mic(self) -> u8 {
        self.mic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranged_valida_y_ajusta() {
        assert_eq!(MicVolume::new(0), None);
        assert_eq!(MicVolume::new(1).map(Ranged::get), Some(1));
        assert_eq!(MicVolume::new(11), None);
        assert_eq!(MicVolume::clamped(0).get(), 1);
        assert_eq!(MicVolume::clamped(200).get(), 10);
    }

    #[test]
    fn volumen_auriculares_57_escalones_invertidos() {
        let todos: Vec<_> = (0..=255).filter_map(HeadphoneVolume::new).collect();
        assert_eq!(todos.len(), usize::from(HeadphoneVolume::STEPS));
        assert_eq!(HeadphoneVolume::clamped(0).percent(), 100);
        assert_eq!(HeadphoneVolume::clamped(56).percent(), 0);
        assert_eq!(HeadphoneVolume::clamped(0).louder().get(), 0);
        assert_eq!(HeadphoneVolume::clamped(56).quieter().get(), 56);
        assert_eq!(HeadphoneVolume::clamped(29).louder().get(), 28);
        assert_eq!(HeadphoneVolume::clamped(29).quieter().get(), 30);
    }

    #[test]
    fn porcentajes_en_los_casos_punto_cinco() {
        // (56 − raw) * 100 / 56 da x,5 exacto en estos raw: se redondea hacia arriba.
        for (raw, esperado) in [(7, 88), (21, 63), (35, 38), (49, 13)] {
            assert_eq!(
                HeadphoneVolume::clamped(raw).percent(),
                esperado,
                "raw {raw}"
            );
        }
        // Batería: raw 1 = 12,5 % → 13 % (Python mostraba 12 %).
        let pct: Vec<u8> = (0..=8).map(|r| Battery::clamped(r).percent()).collect();
        assert_eq!(pct, [0, 13, 25, 38, 50, 63, 75, 88, 100]);
    }

    #[test]
    fn bateria_baja_se_decide_en_raw() {
        assert!(Battery::clamped(0).is_low());
        assert!(Battery::clamped(1).is_low());
        assert!(!Battery::clamped(2).is_low());
    }

    #[test]
    fn timeout_minutos() {
        let m: Vec<_> = (0..=6).map(|r| Timeout::clamped(r).minutes()).collect();
        assert_eq!(
            m,
            [
                None,
                Some(1),
                Some(5),
                Some(10),
                Some(15),
                Some(30),
                Some(60)
            ]
        );
    }

    #[test]
    fn eq_db() {
        assert_eq!(EqLevel::clamped(0).db(), -10.0);
        assert_eq!(EqLevel::FLAT.db(), 0.0);
        assert_eq!(EqLevel::clamped(40).db(), 10.0);
        assert_eq!(EqLevel::clamped(13).db(), -3.5);
        assert_eq!(EqLevel::from_db(-3.5).get(), 13);
        assert_eq!(EqLevel::from_db(99.0).get(), 40);
        assert_eq!(EqLevel::from_db(-99.0).get(), 0);
        assert_eq!(EqLevel::from_db(f32::NAN), EqLevel::FLAT);
        for raw in 0..=40 {
            let nivel = EqLevel::clamped(raw);
            assert_eq!(EqLevel::from_db(nivel.db()), nivel);
        }
    }

    #[test]
    fn presets_eq() {
        assert_eq!(EqPreset::clamped(0).name(), "FLAT");
        assert_eq!(EqPreset::CUSTOM.name(), "CUSTOM EQ");
        assert_eq!(EqPreset::clamped(18).name(), "ROCKET LEAGUE");
        assert_eq!(EqPreset::new(19), None);
    }

    #[test]
    fn escalera_chatmix() {
        assert_eq!(
            CHATMIX_LADDER,
            [0, 8, 16, 25, 33, 41, 50, 58, 66, 75, 83, 91, 100]
        );
    }

    #[test]
    fn chatmix_25_estados_distintos_y_balanceados() {
        let estados: Vec<_> = (0..ChatMix::STATES)
            .map(|i| ChatMix::from_index(i).unwrap())
            .collect();
        let mut pares: Vec<_> = estados.iter().map(|m| (m.game(), m.chat())).collect();
        assert_eq!(pares[0], (100, 0));
        assert_eq!(pares[12], (100, 100));
        assert_eq!(pares[24], (0, 100));
        assert!(pares.iter().all(|&(g, c)| g == 100 || c == 100));
        pares.sort_unstable();
        pares.dedup();
        assert_eq!(pares.len(), 25);
        assert_eq!(ChatMix::from_index(25), None);
    }

    #[test]
    fn chatmix_ida_y_vuelta() {
        for i in 0..ChatMix::STATES {
            let m = ChatMix::from_index(i).unwrap();
            assert_eq!(ChatMix::from_pair_exact(m.game(), m.chat()), Some(m));
            assert_eq!(ChatMix::from_pair(m.game(), m.chat()), m);
        }
    }

    #[test]
    fn chatmix_ajuste_de_perfiles() {
        assert_eq!(ChatMix::from_pair(100, 30).chat(), 33);
        assert_eq!(ChatMix::from_pair(30, 100).game(), 33);
        assert_eq!(ChatMix::from_pair(4, 100).game(), 0); // empate 0/8 → el menor
        assert_eq!(ChatMix::from_pair(80, 60), ChatMix::from_pair(100, 58));
        assert_eq!(ChatMix::from_pair_exact(100, 30), None);
        assert_eq!(ChatMix::from_pair_exact(90, 90), None);
    }

    #[test]
    fn stream_mix_multiplos_de_5() {
        for (v, esperado) in [
            (0, 0),
            (2, 0),
            (3, 5),
            (97, 95),
            (98, 100),
            (100, 100),
            (255, 100),
        ] {
            assert_eq!(snap_stream_level(v), esperado, "v {v}");
        }
        let s = StreamMix::new(42, 101, 7);
        assert_eq!((s.main(), s.aux(), s.mic()), (40, 100, 5));
        assert_eq!(StreamMix::exact(40, 100, 5), Some(s));
        assert_eq!(StreamMix::exact(42, 100, 5), None);
    }

    #[test]
    fn enumerados_ida_y_vuelta() {
        for raw in 0..=255 {
            if let Some(g) = Gain::from_raw(raw) {
                assert_eq!(g.raw(), raw);
            }
        }
        assert_eq!(Gain::from_raw(0), None);
        assert_eq!(Sidetone::from_raw(3), Some(Sidetone::High));
        assert_eq!(LineOut::from_raw(2), Some(LineOut::Stream));
        assert_eq!(AmbientMode::Anc.raw(), 2);
    }
}
