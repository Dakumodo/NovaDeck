//! Pantalla Mezcla con datos de ejemplo, sin DAC ni audio: para mirar el diseño y probar
//! ratón, rueda, teclado y el ajuste a la pantalla. Las órdenes se aplican a un estado
//! simulado, como haría la app.
//!
//! Uso: `cargo run --release -p novadeck-ui --example mezcla -- [sin-base]`

use mixer::Channel;
use protocol::HeadsetStatus;
use protocol::values::{Battery, ChatMix, EqPreset, HeadphoneVolume, StreamMix};
use ui::mezcla::{AppChip, DacLink, MixCmd, MixState};
use ui::principal::Principal;
use ui::{Canvas, Key, View, Waker};

struct Demo {
    screen: Principal,
    state: MixState,
}

impl Demo {
    /// Aplica lo que pidió el usuario al estado simulado y se lo devuelve a la pantalla.
    fn sync(&mut self, changed: bool) -> bool {
        for cmd in self.screen.take_commands() {
            println!("{cmd:?}");
            let s = &mut self.state;
            match cmd {
                MixCmd::Master(v) => s.master = Some(v),
                MixCmd::MasterMute(m) => s.master_muted = m,
                MixCmd::Level(c, v) => s.channels[index(c)].level = v,
                MixCmd::Mute(c, m) => s.channels[index(c)].muted = m,
                MixCmd::ChatMix(m) => s.chatmix = m,
                MixCmd::Mic(v) => s.mic_volume = v,
                MixCmd::Assign { exe, channel } => {
                    let mut moved = None;
                    for list in &mut s.apps {
                        if let Some(k) = list.iter().position(|a| a.exe == exe) {
                            moved = Some(list.remove(k));
                        }
                    }
                    if let Some(chip) = moved {
                        let list = &mut s.apps[index(channel)];
                        list.push(chip);
                        list.sort_by_key(|a| a.name.to_lowercase());
                    }
                }
                // Perfiles simulados: solo la lista y el activo.
                MixCmd::LoadProfile(name) => s.profile = name,
                MixCmd::SaveProfile(name) => {
                    s.profiles.push(name.clone());
                    s.profile = name;
                }
                MixCmd::RenameProfile { old, new } => {
                    for n in &mut s.profiles {
                        if *n == old {
                            n.clone_from(&new);
                        }
                    }
                    if s.profile == old {
                        s.profile = new;
                    }
                }
                MixCmd::DeleteProfile(name) => {
                    s.profiles.retain(|n| *n != name);
                    if s.profile == name {
                        s.profile = s.profiles[0].clone();
                    }
                }
                MixCmd::App(cmd) => println!("ajuste: {cmd:?}"),
                MixCmd::OpenMain
                | MixCmd::PickExe(_)
                | MixCmd::PickedApp { .. }
                | MixCmd::BrowseExe(_)
                | MixCmd::Device(_)
                | MixCmd::ShowSection(_) => {}
            }
        }
        self.screen.set_state(self.state.clone()) || changed
    }
}

fn index(c: Channel) -> usize {
    Channel::ALL.iter().position(|&x| x == c).unwrap_or(0)
}

impl View for Demo {
    fn title(&self) -> &str {
        "NovaDeck · demo"
    }
    fn size(&self) -> (f32, f32) {
        self.screen.size()
    }
    fn min_size(&self) -> (f32, f32) {
        self.screen.min_size()
    }
    fn zoom(&self, w: f32, h: f32) -> f32 {
        self.screen.zoom(w, h)
    }
    fn resize(&mut self, w: f32, h: f32) {
        self.screen.resize(w, h);
    }
    fn paint(&mut self, c: &Canvas<'_>, w: f32, h: f32) {
        self.screen.paint(c, w, h);
    }
    fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        let r = self.screen.mouse_down(x, y);
        self.sync(r)
    }
    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let r = self.screen.mouse_move(x, y);
        self.sync(r)
    }
    fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        let r = self.screen.mouse_up(x, y);
        self.sync(r)
    }
    fn mouse_leave(&mut self) -> bool {
        self.screen.mouse_leave()
    }
    fn wheel(&mut self, x: f32, y: f32, n: i32) -> bool {
        let r = self.screen.wheel(x, y, n);
        self.sync(r)
    }
    fn key(&mut self, k: Key, shift: bool) -> bool {
        let r = self.screen.key(k, shift);
        self.sync(r)
    }
    fn text(&mut self, t: &str) -> bool {
        let r = self.screen.text(t);
        self.sync(r)
    }
}

fn main() -> windows::core::Result<()> {
    let sin_base = std::env::args().any(|a| a == "sin-base");
    let mut state = MixState {
        dac: DacLink::Connected,
        master: Some(HeadphoneVolume::clamped(29)),
        chatmix: ChatMix::from_index(11).unwrap_or(ChatMix::CENTER),
        mic_muted: Some(false),
        stream_mix: StreamMix::new(100, 100, 100),
        headset: Some(HeadsetStatus {
            headset_battery: Battery::clamped(6),
            dock_battery: Some(Battery::clamped(8)),
            connected: true,
        }),
        profile: "Predeterminado".into(),
        profiles: vec!["Predeterminado".into(), "Juego".into(), "Noche".into()],
        eq_preset: EqPreset::clamped(4),
        ..MixState::default()
    };
    state.channels[0].level = 95;
    state.channels[1].level = 80;
    state.channels[2].level = 60;
    state.channels[2].muted = true;
    let chips = |names: &[&str]| names.iter().map(|&n| AppChip::named(n)).collect::<Vec<_>>();
    state.apps = [
        chips(&["Steam", "Apex Legends"]),
        chips(&["Discord"]),
        chips(&["Firefox", "Spotify", "VLC media player", "mpv"]),
        vec![],
    ];
    if sin_base {
        state.dac = DacLink::Searching;
        state.master = None;
        state.headset = None;
    }
    let demo = Demo {
        screen: Principal::new(state.clone(), "mezcla"),
        state,
    };
    ui::run(demo, &Waker::new())?;
    Ok(())
}
