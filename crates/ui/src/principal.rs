//! Ventana principal: barra lateral común y la sección abierta (Mezcla, Ecualizador,
//! Auriculares…).
//! Dibuja la barra, atiende sus clics y `Ctrl+Tab`, y pasa el resto a la sección.

#![forbid(unsafe_code)]

use crate::ajustes::Ajustes;
use crate::auriculares::Auriculares;
use crate::ecualizador::Ecualizador;
use crate::mezcla::{MINIMUM, Mezcla, MixCmd, MixState, PREFERRED, zoom_for};
use crate::perfiles::Perfiles;
use crate::sidebar::{self, NAV_ITEMS, SidebarLayout};
use crate::theme::BG;
use crate::{Canvas, Key, View};

/// Nombre de cada entrada de la barra (lo que se guarda en el INI).
const SECTION_NAMES: [&str; NAV_ITEMS.len()] = [
    "mezcla",
    "ecualizador",
    "auriculares",
    "perfiles",
    "ajustes",
];
/// Secciones que ya existen; las demás salen atenuadas y no responden.
const SECTION_ENABLED: [bool; NAV_ITEMS.len()] = [true; NAV_ITEMS.len()];

/// La ventana principal.
pub struct Principal {
    mezcla: Mezcla,
    ecualizador: Ecualizador,
    auriculares: Auriculares,
    perfiles: Perfiles,
    ajustes: Ajustes,
    side: SidebarLayout,
    /// Entrada de la barra abierta.
    active: usize,
    hover: Option<usize>,
    /// Copia del estado para la tarjeta del aparato.
    state: MixState,
    cmds: Vec<MixCmd>,
}

impl Principal {
    /// `section`: la guardada en el INI; si no existe o no está construida, Mezcla.
    pub fn new(state: MixState, section: &str) -> Self {
        let active = SECTION_NAMES
            .iter()
            .position(|&n| n == section)
            .filter(|&i| SECTION_ENABLED[i])
            .unwrap_or(0);
        Self {
            mezcla: Mezcla::new(state.clone()),
            ecualizador: Ecualizador::new(state.clone()),
            auriculares: Auriculares::new(state.clone()),
            perfiles: Perfiles::new(state.clone()),
            ajustes: Ajustes::new(state.clone()),
            side: SidebarLayout::new(PREFERRED.0, PREFERRED.1),
            active,
            hover: None,
            state,
            cmds: Vec::new(),
        }
    }

    #[cfg(test)]
    fn perfiles_save_rect(&self) -> crate::geom::Rect {
        self.perfiles.save_rect()
    }

    pub fn mezcla_mut(&mut self) -> &mut Mezcla {
        &mut self.mezcla
    }

    /// Estado nuevo desde fuera. Devuelve si cambia lo que se ve.
    pub fn set_state(&mut self, new: MixState) -> bool {
        let side = new != self.state;
        self.state = new.clone();
        let a = self.mezcla.set_state(new.clone());
        let e = self.ecualizador.set_state(new.clone());
        let b = self.auriculares.set_state(new.clone());
        let p = self.perfiles.set_state(new.clone());
        let j = self.ajustes.set_state(new);
        side || a || e || b || p || j
    }

    /// Órdenes pendientes: las de la barra y las de las secciones, en orden.
    pub fn take_commands(&mut self) -> Vec<MixCmd> {
        let mut out = std::mem::take(&mut self.cmds);
        out.extend(self.mezcla.take_commands());
        out.extend(self.ecualizador.take_commands());
        out.extend(self.auriculares.take_commands());
        out.extend(self.perfiles.take_commands());
        out.extend(self.ajustes.take_commands());
        out
    }

    fn open(&mut self, i: usize) -> bool {
        if i == self.active || !SECTION_ENABLED[i] {
            return false;
        }
        // La sección que se deja no puede quedar con un arrastre o un menú a medias.
        self.section().cancel();
        self.active = i;
        self.cmds.push(MixCmd::ShowSection(SECTION_NAMES[i]));
        true
    }

    /// La sección abierta como vista.
    fn section(&mut self) -> &mut dyn View {
        match SECTION_NAMES[self.active] {
            "ecualizador" => &mut self.ecualizador,
            "auriculares" => &mut self.auriculares,
            "perfiles" => &mut self.perfiles,
            "ajustes" => &mut self.ajustes,
            _ => &mut self.mezcla,
        }
    }
}

impl View for Principal {
    fn title(&self) -> &str {
        "NovaDeck"
    }

    fn size(&self) -> (f32, f32) {
        PREFERRED
    }

    fn min_size(&self) -> (f32, f32) {
        MINIMUM
    }

    fn zoom(&self, width: f32, height: f32) -> f32 {
        zoom_for(width, height)
    }

    fn resize(&mut self, width: f32, height: f32) {
        let (w, h) = (width.max(MINIMUM.0), height.max(MINIMUM.1));
        self.side = SidebarLayout::new(w, h);
        self.mezcla.resize(width, height);
        self.ecualizador.resize(width, height);
        self.auriculares.resize(width, height);
        self.perfiles.resize(width, height);
        self.ajustes.resize(width, height);
    }

    fn paint(&mut self, c: &Canvas<'_>, width: f32, height: f32) {
        c.clear(BG);
        sidebar::paint(
            c,
            &self.side,
            self.active,
            SECTION_ENABLED,
            self.hover,
            &self.state,
        );
        self.section().paint(c, width, height);
    }

    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        if self.side.rect.contains(x, y) {
            return self.side.nav_at(x, y).is_some_and(|i| self.open(i));
        }
        self.section().mouse_down(x, y)
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hover = self.side.nav_at(x, y).filter(|&i| SECTION_ENABLED[i]);
        let side = hover != self.hover;
        self.hover = hover;
        // La sección lo recibe siempre: un arrastre puede pasar por encima de la barra.
        self.section().mouse_move(x, y) || side
    }

    fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        self.section().mouse_up(x, y)
    }

    fn mouse_leave(&mut self) -> bool {
        let side = self.hover.take().is_some();
        self.section().mouse_leave() || side
    }

    fn wheel(&mut self, x: f32, y: f32, notches: i32) -> bool {
        self.section().wheel(x, y, notches)
    }

    fn key(&mut self, key: Key, shift: bool) -> bool {
        if key == Key::NextSection {
            let n = NAV_ITEMS.len();
            let next = (1..n)
                .map(|k| {
                    if shift {
                        (self.active + n - k) % n
                    } else {
                        (self.active + k) % n
                    }
                })
                .find(|&i| SECTION_ENABLED[i]);
            return next.is_some_and(|i| self.open(i));
        }
        self.section().key(key, shift)
    }

    fn text(&mut self, s: &str) -> bool {
        self.section().text(s)
    }
}

#[cfg(test)]
mod tests {
    use protocol::values::HeadphoneVolume;

    use super::*;
    use crate::mezcla::{DacLink, MixCmd, MixState};
    use crate::{Key, View};
    use mixer::Channel;

    fn conectado() -> MixState {
        MixState {
            dac: DacLink::Connected,
            master: Some(HeadphoneVolume::clamped(28)),
            ..MixState::default()
        }
    }

    fn principal() -> Principal {
        let mut p = Principal::new(conectado(), "mezcla");
        p.resize(1040.0, 646.0);
        p
    }

    fn clic_en(p: &mut Principal, i: usize) {
        let r = p.side.nav[i];
        p.mouse_down(r.center_x(), r.center_y());
        p.mouse_up(r.center_x(), r.center_y());
    }

    #[test]
    fn la_seccion_abierta_no_se_vuelve_a_abrir() {
        let mut p = principal();
        clic_en(&mut p, 0);
        assert!(p.take_commands().is_empty());
        assert_eq!(p.active, 0);
    }

    #[test]
    fn abrir_ajustes_por_la_barra() {
        let mut p = principal();
        clic_en(&mut p, 4);
        assert_eq!(p.active, 4);
        assert_eq!(p.take_commands(), [MixCmd::ShowSection("ajustes")]);
        assert_eq!(Principal::new(conectado(), "ajustes").active, 4);
    }

    #[test]
    fn ctrl_tab_solo_recorre_las_secciones_que_existen() {
        // Con más de una sección lo cubre `abrir_auriculares_por_la_barra_y_con_ctrl_tab`.
        let mut p = principal();
        let antes = p.active;
        p.key(Key::NextSection, false);
        let despues = p.active;
        assert!(SECTION_ENABLED[despues]);
        if SECTION_ENABLED.iter().filter(|&&e| e).count() == 1 {
            assert_eq!(despues, antes);
            assert!(p.take_commands().is_empty());
        }
    }

    #[test]
    fn lo_que_no_es_la_barra_va_a_la_seccion() {
        let mut p = principal();
        // Botón de silencio de Game en Mezcla: misma posición que con la ventana sola.
        let mut m = crate::mezcla::Mezcla::new(conectado());
        m.resize(1040.0, 646.0);
        let b = m.mute_button_rect(0);
        p.mouse_down(b.center_x(), b.center_y());
        assert_eq!(p.take_commands(), [MixCmd::Mute(Channel::Game, true)]);
    }

    #[test]
    fn abrir_auriculares_por_la_barra_y_con_ctrl_tab() {
        let mut p = principal();
        clic_en(&mut p, 2);
        assert_eq!(p.active, 2);
        assert_eq!(p.take_commands(), [MixCmd::ShowSection("auriculares")]);
        p.key(Key::NextSection, false);
        assert_eq!(p.active, 3); // Perfiles
        p.key(Key::NextSection, false);
        assert_eq!(p.active, 4); // Ajustes
        p.key(Key::NextSection, false);
        assert_eq!(p.active, 0); // vuelta a Mezcla
        p.take_commands();
        p.key(Key::NextSection, true);
        assert_eq!(p.active, 4);
        assert_eq!(Principal::new(conectado(), "auriculares").active, 2);
    }

    #[test]
    fn cambiar_de_seccion_a_mitad_de_un_arrastre_lo_suelta() {
        let mut st = conectado();
        st.device = Some(crate::auriculares::tests_device());
        let mut p = Principal::new(st, "auriculares");
        p.resize(1040.0, 646.0);
        let led = p.auriculares.led_rect();
        p.mouse_down(led.x, led.center_y());
        p.take_commands();
        p.key(Key::NextSection, false); // a Perfiles con el botón aún pulsado
        p.key(Key::NextSection, true); // y de vuelta
        p.take_commands();
        p.mouse_move(led.right(), led.center_y());
        assert!(p.take_commands().is_empty());
    }

    #[test]
    fn abrir_ecualizador_y_recordarlo() {
        let mut p = principal();
        clic_en(&mut p, 1);
        assert_eq!(p.active, 1);
        assert_eq!(p.take_commands(), [MixCmd::ShowSection("ecualizador")]);
        assert_eq!(Principal::new(conectado(), "ecualizador").active, 1);
        p.key(Key::NextSection, false);
        assert_eq!(p.active, 2); // Auriculares
    }

    #[test]
    fn una_seccion_guardada_que_no_existe_abre_mezcla() {
        assert_eq!(Principal::new(conectado(), "rara").active, 0);
        assert_eq!(Principal::new(conectado(), "").active, 0);
    }

    #[test]
    fn abrir_perfiles_y_escribir_llega_a_la_seccion() {
        let mut st = conectado();
        st.profile = "Predeterminado".into();
        st.profiles = vec!["Predeterminado".into()];
        let mut p = Principal::new(st, "mezcla");
        p.resize(1040.0, 646.0);
        clic_en(&mut p, 3);
        assert_eq!(p.active, 3);
        assert_eq!(p.take_commands(), [MixCmd::ShowSection("perfiles")]);
        assert!(!p.text("x")); // sin campo abierto no hace nada
        let save = p.perfiles_save_rect();
        p.mouse_down(save.center_x(), save.center_y());
        assert!(p.text("N"));
        p.key(Key::Enter, false);
        assert_eq!(p.take_commands(), [MixCmd::SaveProfile("N".into())]);
    }
}
