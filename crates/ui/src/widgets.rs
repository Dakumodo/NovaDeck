//! Valores de los controles a partir del ratón y del teclado. Lógica pura, testeable.
//!
//! - Fader de canal: 0–100.
//! - Crossfader de ChatMix: **posición** 0–24 de izquierda (Game) a derecha (Chat), D17.
//!   Se traduce al índice del protocolo con [`chatmix_index`] (doc 02 §4.3: la barra
//!   mapea posición → índice de los 25 estados, nunca a 0–100).

#![forbid(unsafe_code)]

use crate::geom::Rect;
use crate::win::Key;

/// Paso del fader con flechas; con Mayúsculas o RePág/AvPág, [`BIG_STEP`].
pub const STEP: u8 = 1;
pub const BIG_STEP: u8 = 10;
/// Última posición del crossfader (25 posiciones).
pub const CROSSFADER_MAX: u8 = 24;

/// Nivel 0–100 de un fader vertical según la `y` del ratón sobre su pista.
pub fn fader_level_at(track: Rect, y: f32) -> u8 {
    let t = (track.bottom() - y) / track.h;
    (t * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Nuevo nivel de un fader tras una tecla. `None` si la tecla no le afecta.
pub fn fader_key(level: u8, key: Key, shift: bool) -> Option<u8> {
    let step = if shift { BIG_STEP } else { STEP };
    Some(match key {
        Key::Up | Key::Right => level.saturating_add(step).min(100),
        Key::Down | Key::Left => level.saturating_sub(step),
        Key::PageUp => level.saturating_add(BIG_STEP).min(100),
        Key::PageDown => level.saturating_sub(BIG_STEP),
        Key::Home => 100,
        Key::End => 0,
        _ => return None,
    })
}

/// Rueda del ratón sobre un fader: un paso por muesca.
pub fn fader_wheel(level: u8, notches: i32) -> u8 {
    (i32::from(level) + notches).clamp(0, 100) as u8
}

/// Posición 0–24 del crossfader según la `x` del ratón sobre su pista.
pub fn crossfader_pos_at(track: Rect, x: f32) -> u8 {
    let t = (x - track.x) / track.w;
    (t * f32::from(CROSSFADER_MAX))
        .round()
        .clamp(0.0, f32::from(CROSSFADER_MAX)) as u8
}

/// Nueva posición del crossfader tras una tecla. Inicio/Fin = extremos; `C` no: el
/// centro se alcanza con las flechas (tiene muesca visible).
pub fn crossfader_key(pos: u8, key: Key) -> Option<u8> {
    Some(match key {
        Key::Left | Key::Down => pos.saturating_sub(1),
        Key::Right | Key::Up => (pos + 1).min(CROSSFADER_MAX),
        Key::Home => 0,
        Key::End => CROSSFADER_MAX,
        _ => return None,
    })
}

/// `x` del centro de la posición `pos` sobre la pista.
pub fn crossfader_x(track: Rect, pos: u8) -> f32 {
    track.x + track.w * f32::from(pos) / f32::from(CROSSFADER_MAX)
}

/// Posición de la barra (0 = Game a la izquierda, D17) → índice del protocolo
/// (0 = todo Game, 24 = todo Chat). Con Game a la izquierda coinciden.
pub fn chatmix_index(pos: u8) -> u8 {
    pos.min(CROSSFADER_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::values::ChatMix;

    #[test]
    fn fader_raton() {
        let track = Rect::new(0.0, 100.0, 12.0, 200.0);
        assert_eq!(fader_level_at(track, 100.0), 100);
        assert_eq!(fader_level_at(track, 300.0), 0);
        assert_eq!(fader_level_at(track, 200.0), 50);
        assert_eq!(fader_level_at(track, -50.0), 100); // fuera por arriba
        assert_eq!(fader_level_at(track, 999.0), 0); // fuera por abajo
    }

    #[test]
    fn fader_teclado_y_rueda() {
        assert_eq!(fader_key(50, Key::Up, false), Some(51));
        assert_eq!(fader_key(50, Key::Down, true), Some(40));
        assert_eq!(fader_key(95, Key::PageUp, false), Some(100));
        assert_eq!(fader_key(3, Key::PageDown, false), Some(0));
        assert_eq!(fader_key(42, Key::Home, false), Some(100));
        assert_eq!(fader_key(42, Key::End, false), Some(0));
        assert_eq!(fader_key(42, Key::Tab, false), None);
        assert_eq!(fader_wheel(99, 3), 100);
        assert_eq!(fader_wheel(1, -3), 0);
    }

    #[test]
    fn crossfader_25_posiciones() {
        let track = Rect::new(10.0, 0.0, 240.0, 20.0);
        assert_eq!(crossfader_pos_at(track, 10.0), 0);
        assert_eq!(crossfader_pos_at(track, 250.0), 24);
        assert_eq!(crossfader_pos_at(track, 130.0), 12);
        assert_eq!(crossfader_pos_at(track, -100.0), 0);
        for pos in 0..=24 {
            assert_eq!(crossfader_pos_at(track, crossfader_x(track, pos)), pos);
        }
        assert_eq!(crossfader_key(0, Key::Left), Some(0));
        assert_eq!(crossfader_key(24, Key::Right), Some(24));
        assert_eq!(crossfader_key(5, Key::End), Some(24));
    }

    #[test]
    fn posicion_a_estado_del_protocolo() {
        // Izquierda del todo = todo Game; derecha del todo = todo Chat; centro = (100, 100).
        let m = |pos| ChatMix::from_index(chatmix_index(pos)).unwrap();
        assert_eq!((m(0).game(), m(0).chat()), (100, 0));
        assert_eq!((m(24).game(), m(24).chat()), (0, 100));
        assert_eq!((m(12).game(), m(12).chat()), (100, 100));
        assert_eq!((m(11).game(), m(11).chat()), (100, 91));
    }
}
