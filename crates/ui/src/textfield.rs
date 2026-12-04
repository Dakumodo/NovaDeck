//! Edición de una línea de texto corta (nombre de perfil). Lógica pura, testeable: el
//! dibujo lo hace la vista, que mide el texto hasta [`TextField::caret`].
//!
//! Sin selección: cursor, borrar hacia atrás y hacia delante, flechas, Inicio/Fin y
//! pegar (el texto llega por [`TextField::insert`], venga del teclado o del portapapeles).

#![forbid(unsafe_code)]

use crate::win::Key;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    text: String,
    /// Posición del cursor, en caracteres.
    caret: usize,
    max_chars: usize,
}

/// Caracteres que no se aceptan: los de control y los que rompen el INI (`[`, `]`).
fn allowed(c: char) -> bool {
    !c.is_control() && c != '[' && c != ']'
}

impl TextField {
    /// Campo con `text` (recortado a `max_chars`) y el cursor al final.
    pub fn new(text: &str, max_chars: usize) -> Self {
        let mut f = Self {
            text: String::new(),
            caret: 0,
            max_chars,
        };
        f.insert(text);
        f
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Posición del cursor en caracteres.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// El texto antes del cursor (para medir dónde dibujarlo).
    pub fn before_caret(&self) -> &str {
        &self.text[..self.byte(self.caret)]
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte(&self, char_index: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_index)
            .map_or(self.text.len(), |(b, _)| b)
    }

    /// Inserta `s` en el cursor: los saltos de línea pasan a espacio, lo no permitido se
    /// descarta y lo que no quepa se corta. Devuelve si cambió algo.
    pub fn insert(&mut self, s: &str) -> bool {
        let room = self.max_chars.saturating_sub(self.len());
        let add: String = s
            .chars()
            .map(|c| {
                if c == '\n' || c == '\r' || c == '\t' {
                    ' '
                } else {
                    c
                }
            })
            .filter(|&c| allowed(c))
            .take(room)
            .collect();
        if add.is_empty() {
            return false;
        }
        let at = self.byte(self.caret);
        self.text.insert_str(at, &add);
        self.caret += add.chars().count();
        true
    }

    /// Tecla de edición. Devuelve si cambió el texto o el cursor.
    pub fn key(&mut self, key: Key) -> bool {
        let len = self.len();
        match key {
            Key::Backspace if self.caret > 0 => {
                self.caret -= 1;
                let at = self.byte(self.caret);
                self.text.remove(at);
                true
            }
            Key::Delete if self.caret < len => {
                let at = self.byte(self.caret);
                self.text.remove(at);
                true
            }
            Key::Left if self.caret > 0 => {
                self.caret -= 1;
                true
            }
            Key::Right if self.caret < len => {
                self.caret += 1;
                true
            }
            Key::Home if self.caret > 0 => {
                self.caret = 0;
                true
            }
            Key::End if self.caret < len => {
                self.caret = len;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribir_y_mover_el_cursor() {
        let mut f = TextField::new("", 40);
        assert!(f.insert("Jugr"));
        assert!(f.key(Key::Left));
        assert!(f.insert("a"));
        assert_eq!((f.text(), f.caret()), ("Jugar", 4));
        assert_eq!(f.before_caret(), "Juga");
        assert!(f.key(Key::Home));
        assert!(!f.key(Key::Left));
        assert!(f.key(Key::End));
        assert!(!f.key(Key::Right));
        assert_eq!(f.caret(), 5);
    }

    #[test]
    fn borrar_con_acentos_y_ene() {
        let mut f = TextField::new("Música ñ", 40);
        assert!(f.key(Key::Backspace));
        assert_eq!(f.text(), "Música ");
        f.key(Key::Home);
        f.key(Key::Right);
        assert!(f.key(Key::Delete));
        assert_eq!((f.text(), f.caret()), ("Msica ", 1));
        f.key(Key::Right);
        assert_eq!(f.before_caret(), "Ms");
        f.key(Key::Home);
        assert!(!f.key(Key::Backspace));
        f.key(Key::End);
        assert!(!f.key(Key::Delete));
    }

    #[test]
    fn no_pasa_del_maximo() {
        let mut f = TextField::new("abcdefgh", 5);
        assert_eq!(f.text(), "abcde");
        assert!(!f.insert("x"));
        f.key(Key::Backspace);
        assert!(f.insert("xyz"));
        assert_eq!(f.text(), "abcdx");
    }

    #[test]
    fn lo_pegado_se_limpia() {
        let mut f = TextField::new("", 40);
        assert!(f.insert("Perfil [1]\r\nnoche\t\u{7}"));
        assert_eq!(f.text(), "Perfil 1  noche ");
        assert!(!f.insert("[]\u{1}"));
    }
}
