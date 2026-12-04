//! Ventanas Win32: clase, bucle de mensajes, DPI por monitor, ratón y teclado.
//! Traduce los mensajes de Windows a llamadas de [`View`] en DIPs y solo redibuja cuando
//! la vista dice que algo cambió: sin interacción no hay trabajo.
//!
//! - [`run`]: una ventana sola (demos).
//! - [`run_tray`]: la app de bandeja (etapa 1b): ventana principal que se oculta al
//!   cerrar, panel rápido junto al icono, menú contextual y globos de aviso. Se maneja
//!   desde la app con un [`Shell`].
//! - Otros hilos (dispositivo, audio) despiertan la ventana con un [`Waker`].
//!
//! Reentrada: varias llamadas de Win32 (`SetWindowPos`, `DestroyWindow`, el menú
//! contextual, `ReleaseCapture`) vuelven a llamar al procedimiento de ventana antes de
//! volver. Por eso cada tramo toma su propia referencia al `Host` y la suelta antes de
//! esas llamadas, y lo que una vista pide sobre otra ventana se encola (`PostMessage`).
//!
//! Único sitio, junto con `gfx` y `tray`, con `unsafe`.

#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
    GetDpiForSystem, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW,
    DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GWLP_USERDATA, GetCursorPos,
    GetMessageW, GetWindowLongPtrW, HICON, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, IsIconic,
    IsWindowVisible, LoadCursorW, MINMAXINFO, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SM_CXICON, SM_CXSMICON, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
    WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT,
    WM_SETICON, WM_SIZE, WM_USER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_POPUP,
};
use windows::core::{Error, HSTRING, PCWSTR, Result, w};

use crate::gfx::{Canvas, Gfx};
use crate::{autostart, tray};

/// Teclas que entienden los controles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Tab,
    Space,
    Enter,
    Escape,
    /// Borrar hacia atrás (llega por `WM_CHAR`).
    Backspace,
    Delete,
    /// `Ctrl+Tab`: siguiente sección (con `shift`, la anterior).
    NextSection,
}

/// Una pantalla. Todo en DIPs. Los métodos de entrada devuelven `true` si hay que
/// redibujar.
pub trait View {
    fn title(&self) -> &str;
    /// Tamaño preferido del área de cliente. Si no cabe en la pantalla, se reduce hasta
    /// [`View::min_size`].
    fn size(&self) -> (f32, f32);
    /// Tamaño mínimo del área de cliente: la ventana no deja encoger más.
    fn min_size(&self) -> (f32, f32) {
        self.size()
    }
    /// Escala extra sobre la de Windows para un área de cliente de `width`×`height`
    /// DIPs (a la escala de Windows). 1 = ninguna. La ventana dibuja y mide todo como si
    /// el DPI fuera ese factor mayor: texto e iconos siguen nítidos.
    fn zoom(&self, _width: f32, _height: f32) -> f32 {
        1.0
    }
    /// El área de cliente cambió (al crear, redimensionar o cambiar de escala): la vista
    /// recoloca sus controles.
    fn resize(&mut self, _width: f32, _height: f32) {}
    fn paint(&mut self, canvas: &Canvas<'_>, width: f32, height: f32);
    fn mouse_down(&mut self, _x: f32, _y: f32) -> bool {
        false
    }
    fn mouse_move(&mut self, _x: f32, _y: f32) -> bool {
        false
    }
    /// También llega si se pierde la captura a mitad de un arrastre (Alt+Tab…).
    fn mouse_up(&mut self, _x: f32, _y: f32) -> bool {
        false
    }
    /// El ratón salió de la ventana (para quitar resaltados).
    fn mouse_leave(&mut self) -> bool {
        false
    }
    /// `notches` > 0 = rueda hacia arriba.
    fn wheel(&mut self, _x: f32, _y: f32, _notches: i32) -> bool {
        false
    }
    fn key(&mut self, _key: Key, _shift: bool) -> bool {
        false
    }
    /// Texto escrito (un carácter) o pegado con `Ctrl+V`.
    fn text(&mut self, _s: &str) -> bool {
        false
    }
    /// Otro hilo llamó a [`Waker::wake`]: recoger lo pendiente.
    fn wake(&mut self) -> bool {
        false
    }
    /// La ventana se va a mostrar (el panel, cada vez que se abre).
    fn shown(&mut self) {}
    /// Deja de verse (p. ej. se cambia de sección): soltar arrastres y cerrar menús,
    /// para que nada quede a medias al volver.
    fn cancel(&mut self) {}
    /// Windows se apaga o cierra la sesión: después de esto el proceso termina sin
    /// volver de [`run`]. Último momento para dejarlo todo en orden.
    fn end_session(&mut self) {}
}

/// `WM_MOUSELEAVE` (winuser.h). En la crate `windows` solo está en `Win32_UI_Controls`,
/// un módulo enorme para un número.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Eventos de la bandeja con `NOTIFYICON_VERSION_4` (shellapi.h).
const NIN_SELECT: u32 = WM_USER;
const NIN_KEYSELECT: u32 = WM_USER + 1;

/// Mensajes propios.
const WM_WAKE: u32 = WM_APP + 1;
const WM_SHELL: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;

/// Órdenes de [`WM_SHELL`] (en `wParam`).
const SHOW_MAIN: usize = 1;
const HIDE_PANEL: usize = 2;
const NOTIFY: usize = 3;
const QUIT: usize = 4;
const PICK_EXE: usize = 5;

const MAIN_CLASS: PCWSTR = w!("NovaDeckMain");
const PANEL_CLASS: PCWSTR = w!("NovaDeckPanel");

/// Mensaje que manda el Explorador al reiniciarse: hay que volver a poner el icono.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

struct WakerInner {
    hwnd: AtomicIsize,
    /// Ya hay un despertar en la cola: no hace falta otro.
    pending: AtomicBool,
}

/// Despierta la ventana desde otro hilo. Barato y se puede clonar; si la ventana aún no
/// existe o ya se cerró, no hace nada (al crearse se despierta sola una vez).
#[derive(Clone)]
pub struct Waker(Arc<WakerInner>);

impl Default for Waker {
    fn default() -> Self {
        Self::new()
    }
}

impl Waker {
    pub fn new() -> Self {
        Self(Arc::new(WakerInner {
            hwnd: AtomicIsize::new(0),
            pending: AtomicBool::new(false),
        }))
    }

    fn post(&self, msg: u32, wparam: usize) {
        let h = self.0.hwnd.load(Ordering::Acquire);
        if h != 0 {
            // SAFETY: PostMessageW admite cualquier hilo; si la ventana ya no existe,
            // falla sin efecto.
            let _ = unsafe {
                PostMessageW(Some(HWND(h as *mut c_void)), msg, WPARAM(wparam), LPARAM(0))
            };
        }
    }

    /// Pide a la ventana que llame a [`View::wake`]. Varios seguidos se juntan en uno.
    pub fn wake(&self) {
        if !self.0.pending.swap(true, Ordering::AcqRel) {
            self.post(WM_WAKE, 0);
        }
    }

    /// Cierra la app (con bandeja, sale de verdad; sin ella, como la X).
    pub fn close(&self) {
        self.post(WM_SHELL, QUIT);
    }
}

struct Note {
    title: String,
    text: String,
    warning: bool,
}

struct ShellInner {
    main: Cell<HWND>,
    panel: Cell<HWND>,
    panel_size: Cell<(f32, f32)>,
    /// Cuándo se ocultó el panel por perder el foco: un clic en el icono justo después
    /// es el mismo clic que lo cerró, no uno para volver a abrirlo.
    panel_hidden_at: Cell<Option<Instant>>,
    notes: RefCell<Vec<Note>>,
    tip: RefCell<String>,
    tray_icon: Cell<Option<HICON>>,
    /// Ya se avisó de que cerrar la ventana no cierra la app.
    hint_shown: Cell<bool>,
    /// Ruta elegida en el diálogo de [`Shell::pick_exe`], hasta que la recoja la app.
    picked: RefCell<Option<String>>,
    /// La X oculta la ventana en la bandeja (si no, cierra NovaDeck).
    close_to_tray: Cell<bool>,
    /// Arranque con Windows leído del registro (`None` = hay que releerlo).
    autostart: Cell<Option<bool>>,
    /// Perfiles para el menú de la bandeja y el activo.
    profiles: RefCell<(Vec<String>, String)>,
    /// Perfil elegido en ese menú, hasta que lo recoja la app.
    profile_choice: RefCell<Option<String>>,
}

/// Mando de la app de bandeja desde el hilo de la ventana: abrir, ocultar el panel,
/// avisar, salir. Todo se encola: es seguro llamarlo desde dentro de una vista.
#[derive(Clone)]
pub struct Shell(Rc<ShellInner>);

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    pub fn new() -> Self {
        Self(Rc::new(ShellInner {
            main: Cell::new(HWND::default()),
            panel: Cell::new(HWND::default()),
            panel_size: Cell::new((0.0, 0.0)),
            panel_hidden_at: Cell::new(None),
            notes: RefCell::new(Vec::new()),
            tip: RefCell::new("NovaDeck".into()),
            tray_icon: Cell::new(None),
            hint_shown: Cell::new(false),
            picked: RefCell::new(None),
            close_to_tray: Cell::new(true),
            autostart: Cell::new(None),
            profiles: RefCell::new((Vec::new(), String::new())),
            profile_choice: RefCell::new(None),
        }))
    }

    /// Perfiles que ofrece el menú de la bandeja; `active` sale marcado.
    pub fn set_profiles(&self, names: &[String], active: &str) {
        let mut p = self.0.profiles.borrow_mut();
        if p.0 != names || p.1 != active {
            *p = (names.to_vec(), active.to_owned());
        }
    }

    /// Perfil elegido en el menú de la bandeja (una vez).
    pub fn take_profile_choice(&self) -> Option<String> {
        self.0.profile_choice.borrow_mut().take()
    }

    /// Qué hace la X de la ventana principal: ocultarla (`true`) o salir.
    pub fn set_close_to_tray(&self, on: bool) {
        self.0.close_to_tray.set(on);
    }

    /// ¿Arranca con Windows? (registro del usuario; se lee una vez y se recuerda).
    pub fn autostart(&self) -> bool {
        if let Some(on) = self.0.autostart.get() {
            return on;
        }
        let on = autostart::enabled();
        self.0.autostart.set(Some(on));
        on
    }

    /// Activa o desactiva el arranque con Windows. Si Windows no deja, avisa.
    pub fn set_autostart(&self, on: bool) {
        if !autostart::set(on) {
            self.notify(
                "No se pudo cambiar el arranque",
                "Windows no dejó escribir en el registro del usuario.",
                true,
            );
        }
        self.0.autostart.set(None);
    }

    /// Abre la carpeta en el Explorador. Si no se puede, avisa.
    pub fn open_folder(&self, path: &std::path::Path) {
        if !tray::open_folder(path) {
            self.notify(
                "No se pudo abrir la carpeta",
                &path.display().to_string(),
                true,
            );
        }
    }

    fn post(&self, cmd: usize) {
        let h = self.0.main.get();
        if !h.is_invalid() {
            // SAFETY: ventana propia del mismo hilo; si ya no existe, falla sin efecto.
            let _ = unsafe { PostMessageW(Some(h), WM_SHELL, WPARAM(cmd), LPARAM(0)) };
        }
    }

    /// Muestra y trae al frente la ventana principal (y cierra el panel).
    pub fn show_main(&self) {
        self.post(SHOW_MAIN);
    }

    pub fn hide_panel(&self) {
        self.post(HIDE_PANEL);
    }

    /// Globo de aviso de la bandeja.
    pub fn notify(&self, title: &str, text: &str, warning: bool) {
        self.0.notes.borrow_mut().push(Note {
            title: title.into(),
            text: text.into(),
            warning,
        });
        self.post(NOTIFY);
    }

    /// Abre el diálogo para elegir un `.exe` (fuera de la vista: es modal). Al cerrarlo, la
    /// ventana principal se despierta ([`View::wake`]) y la ruta está en
    /// [`Shell::take_picked`] (nada si se canceló).
    pub fn pick_exe(&self) {
        self.post(PICK_EXE);
    }

    /// Ruta elegida en el último diálogo, si no se ha recogido ya.
    pub fn take_picked(&self) -> Option<String> {
        self.0.picked.borrow_mut().take()
    }

    fn pick_exe_now(&self) {
        let main = self.0.main.get();
        let picked = crate::filedlg::open_exe(main);
        *self.0.picked.borrow_mut() = picked;
        // SAFETY: ventana propia del mismo hilo; si ya no existe, falla sin efecto.
        let _ = unsafe { PostMessageW(Some(main), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }

    /// Ya se mostró el aviso de la bandeja (o no tocaba mostrarlo).
    pub fn close_hint_shown(&self) -> bool {
        self.0.hint_shown.get()
    }

    /// Texto al pasar el ratón por el icono.
    pub fn set_tip(&self, tip: &str) {
        if *self.0.tip.borrow() == tip {
            return;
        }
        *self.0.tip.borrow_mut() = tip.into();
        let h = self.0.main.get();
        if !h.is_invalid() {
            tray::set_tip(h, tip);
        }
    }

    /// Cierra el panel y la ventana: [`run_tray`] vuelve.
    pub fn quit(&self) {
        self.post(QUIT);
    }

    fn invalidate_all(&self) {
        for h in [self.0.main.get(), self.0.panel.get()] {
            if !h.is_invalid() {
                invalidate(h);
            }
        }
    }

    fn panel_visible(&self) -> bool {
        let p = self.0.panel.get();
        // SAFETY: consulta sobre una ventana propia.
        !p.is_invalid() && unsafe { IsWindowVisible(p) }.as_bool()
    }

    fn hide_panel_now(&self) {
        if self.panel_visible() {
            // SAFETY: ventana propia; ShowWindow solo manda mensajes al propio panel.
            unsafe {
                let _ = ShowWindow(self.0.panel.get(), SW_HIDE);
            }
            self.0.panel_hidden_at.set(Some(Instant::now()));
        }
    }

    /// Abre el panel junto al icono, o lo cierra si está abierto.
    fn toggle_panel(&self) {
        if self.panel_visible() {
            self.hide_panel_now();
            return;
        }
        if self
            .0
            .panel_hidden_at
            .get()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
        {
            return; // el clic que lo cerró al quitarle el foco
        }
        let (main, panel) = (self.0.main.get(), self.0.panel.get());
        if panel.is_invalid() {
            return;
        }
        let (x, y, w, h, _dpi) = tray::panel_placement(main, self.0.panel_size.get());
        // SAFETY: ventanas propias del mismo hilo. Ninguna referencia al estado de la
        // ventana principal está viva aquí (se llama desde el tramo sin `Host`).
        unsafe {
            SendMessageW(panel, WM_PANEL_SHOWN, None, None);
            let _ = SetWindowPos(panel, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(panel);
        }
    }

    fn show_main_now(&self) {
        self.hide_panel_now();
        let h = self.0.main.get();
        // SAFETY: ventana propia; se llama desde el tramo sin referencias al `Host`.
        unsafe {
            let cmd = if IsIconic(h).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(h, cmd);
            let _ = SetForegroundWindow(h);
        }
    }

    fn flush_notes(&self) {
        let notes = std::mem::take(&mut *self.0.notes.borrow_mut());
        let h = self.0.main.get();
        for n in notes {
            tray::balloon(h, &n.title, &n.text, n.warning);
        }
    }
}

/// Mensaje interno: el panel se va a mostrar.
const WM_PANEL_SHOWN: u32 = WM_APP + 4;

/// Si ya hay un NovaDeck abierto, lo trae al frente y devuelve `true`.
pub fn activate_existing() -> bool {
    // SAFETY: búsqueda por nombre de clase y mensaje encolado a esa ventana.
    unsafe {
        let Ok(h) = FindWindowW(MAIN_CLASS, PCWSTR::null()) else {
            return false;
        };
        if h.is_invalid() {
            return false;
        }
        // Esta instancia la abrió el usuario (tiene el primer plano): se lo cede a la otra.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        PostMessageW(Some(h), WM_SHELL, WPARAM(SHOW_MAIN), LPARAM(0)).is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// Ventana sola: la X la cierra.
    Plain,
    /// Ventana principal de la app de bandeja: la X la oculta.
    Main,
    /// Panel rápido: se oculta al perder el foco o con Esc.
    Panel,
}

struct Host<V> {
    view: V,
    gfx: Gfx,
    /// DPI del monitor.
    dpi: u32,
    /// Escala extra de la vista ([`View::zoom`]).
    zoom: f32,
    size_px: (u32, u32),
    /// Se pidió a Windows el aviso de que el ratón sale.
    tracking: bool,
    role: Role,
    waker: Option<Waker>,
    shell: Option<Shell>,
    /// Primera mitad de un carácter fuera del plano básico (`WM_CHAR` llega en UTF-16).
    high_surrogate: Option<u16>,
    /// Dónde dejar la vista al destruirse la ventana (vive en la pila de `run`).
    out: *mut Option<V>,
}

const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;
const EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(0);

fn to_px(dip: f32, dpi: u32) -> i32 {
    (dip * dpi as f32 / 96.0).round() as i32
}

/// Píxeles que añaden el marco y la barra de título a un área de cliente, con ese DPI.
fn frame_px(dpi: u32) -> (i32, i32) {
    let mut r = RECT::default();
    // SAFETY: solo escribe en el RECT local.
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, EX_STYLE, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

impl<V: View> Host<V> {
    /// DPI con el que se dibuja y se mide: el del monitor por el zoom.
    fn draw_dpi(&self) -> f32 {
        self.dpi as f32 * self.zoom
    }

    fn to_dip(&self, px: i32) -> f32 {
        px as f32 * 96.0 / self.draw_dpi()
    }

    /// Vuelve a pedir el zoom a la vista para el tamaño actual.
    fn update_zoom(&mut self) {
        let (w, h) = self.size_px;
        let base = |px: u32| px as f32 * 96.0 / self.dpi as f32;
        let zoom = self.view.zoom(base(w), base(h)).max(0.25);
        if zoom != self.zoom {
            self.zoom = zoom;
            self.gfx.set_dpi(self.draw_dpi());
        }
    }

    fn size_dip(&self) -> (f32, f32) {
        let (w, h) = self.size_px;
        (self.to_dip(w as i32), self.to_dip(h as i32))
    }

    /// Avisa a la vista del tamaño actual en DIPs.
    fn sync_view(&mut self) {
        let (w, h) = self.size_dip();
        self.view.resize(w, h);
    }

    fn paint(&mut self, hwnd: HWND) {
        let (w, h) = self.size_px;
        let (wd, hd) = self.size_dip();
        let dpi = self.draw_dpi();
        let Host { view, gfx, .. } = self;
        let _ = gfx.draw(hwnd, (w, h), dpi, |c| view.paint(c, wd, hd));
    }
}

fn low(v: usize) -> u32 {
    (v & 0xFFFF) as u32
}

fn high(v: usize) -> u32 {
    ((v >> 16) & 0xFFFF) as u32
}

/// Coordenadas con signo empaquetadas en 32 bits (ratón, bandeja).
fn split(v: usize) -> (i32, i32) {
    (low(v) as u16 as i16 as i32, high(v) as u16 as i16 as i32)
}

fn key_from(vk: u16) -> Option<Key> {
    Some(match vk {
        v if v == VK_UP.0 => Key::Up,
        v if v == VK_DOWN.0 => Key::Down,
        v if v == VK_LEFT.0 => Key::Left,
        v if v == VK_RIGHT.0 => Key::Right,
        v if v == VK_PRIOR.0 => Key::PageUp,
        v if v == VK_NEXT.0 => Key::PageDown,
        v if v == VK_HOME.0 => Key::Home,
        v if v == VK_END.0 => Key::End,
        v if v == VK_TAB.0 => Key::Tab,
        v if v == VK_SPACE.0 => Key::Space,
        v if v == VK_RETURN.0 => Key::Enter,
        v if v == VK_ESCAPE.0 => Key::Escape,
        v if v == VK_DELETE.0 => Key::Delete,
        _ => return None,
    })
}

fn invalidate(hwnd: HWND) {
    // SAFETY: ventana propia (del mismo hilo).
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Nombre de clase único por llamada (ventanas sueltas de [`run`]).
fn unique_class() -> HSTRING {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    HSTRING::from(format!(
        "NovaDeckWindow{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Texto del portapapeles, si lo hay.
fn clipboard_text(hwnd: HWND) -> Option<String> {
    /// `CF_UNICODETEXT` (winuser.h). En la crate `windows` está en `Win32_System_Ole`.
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: el portapapeles se abre y se cierra aquí mismo; el bloque de memoria se
    // lee solo entre `GlobalLock` y `GlobalUnlock`, hasta el primer 0 (texto UTF-16
    // terminado en nulo, como garantiza CF_UNICODETEXT).
    unsafe {
        IsClipboardFormatAvailable(CF_UNICODETEXT).ok()?;
        OpenClipboard(Some(hwnd)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|data| {
            let mem = HGLOBAL(data.0);
            let p = GlobalLock(mem) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let t = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(mem);
            Some(t)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Monitor del cursor: su área de trabajo y su DPI.
fn cursor_monitor() -> (RECT, u32) {
    // SAFETY: locales; la API rellena `info` y los DPI.
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut dpi_y) = (0, 0);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).is_err() || dpi == 0 {
            dpi = GetDpiForSystem();
        }
        (info.rcWork, dpi)
    }
}

/// Ventana con marco: en el monitor del cursor, centrada en su área de trabajo; si el
/// tamaño preferido no cabe, se reduce hasta el mínimo.
fn framed_rect(view: &impl View) -> (i32, i32, i32, i32, u32) {
    let (work, dpi) = cursor_monitor();
    let (fw, fh) = frame_px(dpi);
    let (pref_w, pref_h) = view.size();
    let (min_w, min_h) = view.min_size();
    let (work_w, work_h) = (work.right - work.left, work.bottom - work.top);
    let client_w = to_px(pref_w, dpi).min(work_w - fw).max(to_px(min_w, dpi));
    let client_h = to_px(pref_h, dpi).min(work_h - fh).max(to_px(min_h, dpi));
    let (win_w, win_h) = (client_w + fw, client_h + fh);
    let x = work.left + (work_w - win_w).max(0) / 2;
    let y = work.top + (work_h - win_h).max(0) / 2;
    (x, y, win_w, win_h, dpi)
}

/// Iconos de la app para la ventana (barra de tareas y Alt+Tab).
fn set_window_icons(hwnd: HWND, dpi: u32, keep: &mut Vec<HICON>) {
    // SAFETY: tamaños del sistema para ese DPI; los iconos se guardan en `keep` para
    // destruirlos al final.
    unsafe {
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi).max(16) as u32;
            if let Some(icon) = tray::app_hicon(size) {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
                keep.push(icon);
            }
        }
    }
}

struct Spec {
    class: PCWSTR,
    style: WINDOW_STYLE,
    ex: WINDOW_EX_STYLE,
    rect: (i32, i32, i32, i32),
    dpi: u32,
    role: Role,
}

/// Registra la clase y crea la ventana de `view`. El `Host` queda en la ventana hasta
/// WM_NCDESTROY, que deja la vista en `out`.
///
/// # Safety
/// `out` debe seguir vivo hasta que la ventana se destruya.
unsafe fn create<V: View + 'static>(
    view: V,
    spec: Spec,
    waker: Option<&Waker>,
    shell: Option<&Shell>,
    out: *mut Option<V>,
) -> Result<HWND> {
    // SAFETY: secuencia estándar de registro y creación; el puntero del `Host` lo libera
    // WM_NCDESTROY o, si la ventana no llegó a nacer, esta misma función.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc::<V>),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: spec.class,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        let title = HSTRING::from(view.title());
        let host = Box::into_raw(Box::new(Host {
            view,
            gfx: Gfx::new()?,
            dpi: spec.dpi,
            zoom: 1.0,
            size_px: (0, 0),
            tracking: false,
            role: spec.role,
            waker: waker.cloned(),
            shell: shell.cloned(),
            high_surrogate: None,
            out,
        }));
        let (x, y, w, h) = spec.rect;
        match CreateWindowExW(
            spec.ex,
            spec.class,
            &title,
            spec.style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            Some(host as *const c_void),
        ) {
            Ok(hwnd) => {
                let dark: i32 = 1;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark as *const i32 as *const c_void,
                    size_of::<i32>() as u32,
                );
                Ok(hwnd)
            }
            Err(e) => {
                // Si la ventana llegó a nacer, WM_NCDESTROY ya liberó el Host (y dejó la
                // vista en `out`); si no, sigue siendo nuestro.
                if (*out).is_none() {
                    drop(Box::from_raw(host));
                }
                Err(e)
            }
        }
    }
}

fn message_loop() {
    let mut msg = MSG::default();
    // SAFETY: bucle estándar del hilo de las ventanas.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Crea la ventana de `view`, atiende mensajes hasta que se cierra y devuelve la vista
/// (para el cierre ordenado de quien la usa). `waker` queda ligado a esta ventana.
pub fn run<V: View + 'static>(view: V, waker: &Waker) -> Result<V> {
    let mut out: Option<V> = None;
    // SAFETY: `out` vive hasta el final de la función, después del bucle de mensajes.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let (x, y, w, h, dpi) = framed_rect(&view);
        let class = unique_class();
        let spec = Spec {
            class: PCWSTR(class.as_ptr()),
            style: STYLE,
            ex: EX_STYLE,
            rect: (x, y, w, h),
            dpi,
            role: Role::Plain,
        };
        let hwnd = create(view, spec, Some(waker), None, &mut out)?;
        let mut icons = Vec::new();
        set_window_icons(hwnd, dpi, &mut icons);
        waker.0.hwnd.store(hwnd.0 as isize, Ordering::Release);
        let _ = ShowWindow(hwnd, SW_SHOW);
        // Lo que otros hilos dejaron antes de que existiera la ventana.
        waker.0.pending.store(false, Ordering::Release);
        waker.wake();
        message_loop();
        icons.into_iter().for_each(tray::destroy_icon);
    }
    out.ok_or_else(Error::from_thread)
}

/// Opciones de [`run_tray`].
pub struct TrayOptions {
    /// Empezar solo en la bandeja (arranque con Windows).
    pub start_hidden: bool,
    /// Avisar, la primera vez que se cierre la ventana, de que NovaDeck sigue en la
    /// bandeja. Tras avisar se despierta la ventana principal y
    /// [`Shell::close_hint_shown`] lo dice, para guardarlo.
    pub close_hint: bool,
}

/// App de bandeja: ventana principal `main` (la X la oculta), panel `panel` junto al
/// icono (clic izquierdo), menú con "Abrir" y "Salir" (clic derecho), doble clic abre la
/// ventana. Vuelve al salir (menú, [`Shell::quit`] o [`Waker::close`]) con las dos vistas.
pub fn run_tray<M: View + 'static, P: View + 'static>(
    main: M,
    panel: P,
    waker: &Waker,
    shell: &Shell,
    opts: TrayOptions,
) -> Result<(M, P)> {
    let mut out_main: Option<M> = None;
    let mut out_panel: Option<P> = None;
    // Sin aviso pendiente, cuenta como ya mostrado.
    shell.0.hint_shown.set(!opts.close_hint);
    // SAFETY: `out_main` y `out_panel` viven hasta el final, después del bucle.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Si arranca con Windows pero la app cambió de sitio, la ruta se corrige.
        autostart::refresh();
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );

        let (x, y, w, h, dpi) = framed_rect(&main);
        let main_spec = Spec {
            class: MAIN_CLASS,
            style: STYLE,
            ex: EX_STYLE,
            rect: (x, y, w, h),
            dpi,
            role: Role::Main,
        };
        let hmain = create(main, main_spec, Some(waker), Some(shell), &mut out_main)?;
        shell.0.main.set(hmain);

        let panel_size = panel.size();
        shell.0.panel_size.set(panel_size);
        let panel_spec = Spec {
            class: PANEL_CLASS,
            style: WS_POPUP,
            ex: WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            rect: (0, 0, to_px(panel_size.0, dpi), to_px(panel_size.1, dpi)),
            dpi,
            role: Role::Panel,
        };
        let hpanel = match create(panel, panel_spec, None, Some(shell), &mut out_panel) {
            Ok(h) => h,
            Err(e) => {
                let _ = DestroyWindow(hmain);
                message_loop();
                return Err(e);
            }
        };
        shell.0.panel.set(hpanel);
        // Panel con esquinas redondeadas y borde fino, como un menú de Windows 11.
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hpanel,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const c_void,
            size_of_val(&round) as u32,
        );
        let border = COLORREF(0x00_38_2F_2A); // #2A2F38 en BGR
        let _ = DwmSetWindowAttribute(
            hpanel,
            DWMWA_BORDER_COLOR,
            &border as *const _ as *const c_void,
            size_of::<COLORREF>() as u32,
        );

        let mut icons = Vec::new();
        set_window_icons(hmain, dpi, &mut icons);
        let tray_size = GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16) as u32;
        let tray_icon = tray::app_hicon(tray_size);
        shell.0.tray_icon.set(tray_icon);
        if let Some(icon) = tray_icon {
            tray::add(hmain, WM_TRAY, icon, &shell.0.tip.borrow());
            icons.push(icon);
        }

        waker.0.hwnd.store(hmain.0 as isize, Ordering::Release);
        // `novadeck.exe --salir` desde fuera: el mismo cierre que "Salir".
        crate::quit::listen(waker.clone());
        if !opts.start_hidden {
            let _ = ShowWindow(hmain, SW_SHOW);
        }
        waker.0.pending.store(false, Ordering::Release);
        waker.wake();
        message_loop();
        icons.into_iter().for_each(tray::destroy_icon);
    }
    match (out_main, out_panel) {
        (Some(m), Some(p)) => Ok((m, p)),
        _ => Err(Error::from_thread()),
    }
}

/// Referencia al `Host` de la ventana para un tramo corto.
///
/// # Safety
/// `ptr` es el `Host<V>` vivo de esta ventana y no hay otra referencia en uso.
unsafe fn host<'a, V>(ptr: *mut Host<V>) -> &'a mut Host<V> {
    // SAFETY: lo garantiza quien llama.
    unsafe { &mut *ptr }
}

unsafe extern "system" fn wndproc<V: View>(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: el puntero de GWLP_USERDATA es el `Host<V>` creado en `create`, válido
    // desde WM_NCCREATE hasta WM_NCDESTROY y solo usado en el hilo de la ventana. Cada
    // tramo toma su referencia con `host(ptr)` y no la usa después de llamadas que
    // puedan volver a entrar aquí.
    unsafe {
        if msg == WM_NCCREATE {
            let cs = lparam.0 as *const CREATESTRUCTW;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Host<V>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let host = Box::from_raw(ptr);
            if let Some(w) = &host.waker {
                w.0.hwnd.store(0, Ordering::Release);
            }
            *host.out = Some(host.view);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        // Tramo sin `Host`: órdenes que crean, muestran o destruyen ventanas (y vuelven
        // a entrar en los procedimientos).
        let role = host(ptr).role;
        let shell = host(ptr).shell.clone();
        if let Some(r) = shell_message(hwnd, role, shell.as_ref(), msg, wparam, lparam) {
            return r;
        }

        let redraw = |changed: bool| {
            if changed {
                match &shell {
                    Some(s) => s.invalidate_all(),
                    None => invalidate(hwnd),
                }
            }
            LRESULT(0)
        };
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                host(ptr).paint(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1), // lo pinta todo Direct2D: sin parpadeo
            WM_SIZE => {
                let h = host(ptr);
                let v = lparam.0 as usize;
                h.size_px = (low(v), high(v));
                h.gfx.resize(low(v), high(v));
                h.update_zoom();
                h.sync_view();
                redraw(true)
            }
            WM_DPICHANGED => {
                let dpi = low(wparam.0);
                let size = {
                    let h = host(ptr);
                    h.dpi = dpi;
                    h.gfx.set_dpi(h.draw_dpi());
                    h.view.size()
                };
                if role == Role::Panel {
                    // Tamaño fijo en DIPs: se recalcula en píxeles y no se mueve (lo
                    // coloca quien lo abre).
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        0,
                        0,
                        to_px(size.0, dpi),
                        to_px(size.1, dpi),
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                } else {
                    let r = *(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                // Si el tamaño en píxeles no cambió no llega WM_SIZE, pero en DIPs sí.
                let h = host(ptr);
                h.update_zoom();
                h.sync_view();
                redraw(true)
            }
            WM_GETMINMAXINFO => {
                let h = host(ptr);
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                let (fw, fh) = frame_px(h.dpi);
                let (mw, mh) = h.view.min_size();
                mmi.ptMinTrackSize = POINT {
                    x: to_px(mw, h.dpi) + fw,
                    y: to_px(mh, h.dpi) + fh,
                };
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                let h = host(ptr);
                let (x, y) = split(lparam.0 as usize);
                redraw(h.view.mouse_down(h.to_dip(x), h.to_dip(y)))
            }
            WM_MOUSEMOVE => {
                let h = host(ptr);
                if !h.tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    h.tracking = TrackMouseEvent(&mut tme).is_ok();
                }
                let (x, y) = split(lparam.0 as usize);
                redraw(h.view.mouse_move(h.to_dip(x), h.to_dip(y)))
            }
            WM_MOUSELEAVE => {
                let h = host(ptr);
                h.tracking = false;
                redraw(h.view.mouse_leave())
            }
            WM_LBUTTONUP => {
                let changed = {
                    let h = host(ptr);
                    let (x, y) = split(lparam.0 as usize);
                    h.view.mouse_up(h.to_dip(x), h.to_dip(y))
                };
                let _ = ReleaseCapture(); // manda WM_CAPTURECHANGED a esta misma ventana
                redraw(changed)
            }
            WM_CAPTURECHANGED => {
                // Captura perdida sin soltar el botón: se termina el arrastre igual.
                redraw(host(ptr).view.mouse_up(-1.0, -1.0))
            }
            WM_MOUSEWHEEL => {
                let delta = high(wparam.0) as u16 as i16 as i32;
                let (sx, sy) = split(lparam.0 as usize); // en coordenadas de pantalla
                let mut p = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut p);
                let h = host(ptr);
                let notches = delta / 120;
                redraw(h.view.wheel(h.to_dip(p.x), h.to_dip(p.y), notches))
            }
            WM_KEYDOWN => match key_from(wparam.0 as u16) {
                Some(Key::Escape) if role == Role::Panel => {
                    if let Some(s) = &shell {
                        s.hide_panel();
                    }
                    LRESULT(0)
                }
                Some(k) => {
                    let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
                    let ctrl = GetKeyState(i32::from(VK_CONTROL.0)) < 0;
                    let k = if k == Key::Tab && ctrl {
                        Key::NextSection
                    } else {
                        k
                    };
                    redraw(host(ptr).view.key(k, shift))
                }
                None => DefWindowProcW(hwnd, msg, wparam, lparam),
            },
            WM_CHAR => {
                let unit = wparam.0 as u16;
                let h = host(ptr);
                let changed = match unit {
                    0x08 => h.view.key(Key::Backspace, false),
                    0x16 => clipboard_text(hwnd).is_some_and(|t| h.view.text(&t)),
                    0xD800..=0xDBFF => {
                        h.high_surrogate = Some(unit);
                        false
                    }
                    _ => {
                        let units = match h.high_surrogate.take() {
                            Some(hi) => vec![hi, unit],
                            None => vec![unit],
                        };
                        match String::from_utf16(&units) {
                            Ok(t) if !t.chars().any(char::is_control) => h.view.text(&t),
                            _ => false,
                        }
                    }
                };
                redraw(changed)
            }
            WM_WAKE => {
                let h = host(ptr);
                if let Some(w) = &h.waker {
                    w.0.pending.store(false, Ordering::Release);
                }
                redraw(h.view.wake())
            }
            WM_PANEL_SHOWN => {
                host(ptr).view.shown();
                LRESULT(0)
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 && role != Role::Panel {
                    host(ptr).view.end_session();
                    if let Some(s) = &shell {
                        tray::remove(s.0.main.get());
                    }
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                if role != Role::Panel {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Mensajes de la app de bandeja que no tocan el `Host`: abrir, ocultar, menú, globos,
/// salir. `None` = no es uno de estos.
///
/// # Safety
/// Llamar desde el procedimiento de `hwnd`, sin referencias vivas a su `Host`.
unsafe fn shell_message(
    hwnd: HWND,
    role: Role,
    shell: Option<&Shell>,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    let shell = shell?;
    let done = Some(LRESULT(0));
    // SAFETY: ventanas propias del mismo hilo; lo garantiza quien llama.
    unsafe {
        match (role, msg) {
            (Role::Main, WM_CLOSE) if !shell.0.close_to_tray.get() => {
                // Ajustes: la X cierra NovaDeck, igual que "Salir" del menú.
                shell.quit();
                done
            }
            (Role::Main, WM_CLOSE) => {
                // La X oculta: la app sigue en la bandeja. Se avisa la primera vez.
                shell.hide_panel_now();
                let _ = ShowWindow(hwnd, SW_HIDE);
                if !shell.0.hint_shown.replace(true) {
                    tray::balloon(
                        hwnd,
                        "NovaDeck sigue en la bandeja",
                        "La mezcla sigue funcionando. Para salir: clic derecho en el icono → Salir.",
                        false,
                    );
                    // Que la app lo guarde: no vuelve a salir.
                    let _ = PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0));
                }
                done
            }
            (Role::Main, WM_SHELL) => {
                match wparam.0 {
                    SHOW_MAIN => shell.show_main_now(),
                    HIDE_PANEL => shell.hide_panel_now(),
                    NOTIFY => shell.flush_notes(),
                    PICK_EXE => shell.pick_exe_now(),
                    QUIT => {
                        tray::remove(hwnd);
                        let panel = shell.0.panel.replace(HWND::default());
                        if !panel.is_invalid() {
                            let _ = DestroyWindow(panel);
                        }
                        shell.0.main.set(HWND::default());
                        let _ = DestroyWindow(hwnd); // libera el Host: no tocarlo después
                    }
                    _ => {}
                }
                done
            }
            (Role::Main, WM_TRAY) => {
                match low(lparam.0 as usize) {
                    NIN_SELECT | NIN_KEYSELECT => shell.toggle_panel(),
                    WM_LBUTTONDBLCLK => shell.show_main_now(),
                    WM_CONTEXTMENU => {
                        shell.hide_panel_now();
                        let (x, y) = split(wparam.0);
                        let (names, active) = shell.0.profiles.borrow().clone();
                        let active = names.iter().position(|n| *n == active);
                        let choice =
                            tray::context_menu(hwnd, x, y, autostart::enabled(), (&names, active));
                        match choice {
                            Some(tray::MenuChoice::Open) => shell.show_main_now(),
                            Some(tray::MenuChoice::Profile(i)) => {
                                *shell.0.profile_choice.borrow_mut() = names.get(i).cloned();
                                let _ = PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0));
                            }
                            Some(tray::MenuChoice::Autostart) => {
                                let on = !autostart::enabled();
                                if !autostart::set(on) {
                                    tray::balloon(
                                        hwnd,
                                        "No se pudo cambiar el arranque",
                                        "Windows no dejó escribir en el registro del usuario.",
                                        true,
                                    );
                                }
                                // Que la sección Ajustes lo vea.
                                shell.0.autostart.set(None);
                                let _ = PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0));
                            }
                            Some(tray::MenuChoice::Quit) => shell.quit(),
                            None => {}
                        }
                    }
                    _ => {}
                }
                done
            }
            (Role::Main, m) if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
                // El Explorador se reinició: el icono se perdió con él.
                if let Some(icon) = shell.0.tray_icon.get() {
                    tray::add(hwnd, WM_TRAY, icon, &shell.0.tip.borrow());
                }
                done
            }
            (Role::Panel, WM_ACTIVATE) if low(wparam.0) == WA_INACTIVE => {
                shell.hide_panel_now();
                done
            }
            (Role::Panel, WM_CLOSE) => {
                shell.hide_panel_now();
                done
            }
            _ => None,
        }
    }
}
