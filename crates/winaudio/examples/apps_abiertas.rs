//! Lista las apps abiertas con ventana, como las ofrece el botón "+" de Mezcla.
//! Solo lee: no toca volúmenes ni el DAC.

fn main() {
    for path in winaudio::running_apps() {
        let d = winaudio::app_details(&path, 32);
        let icono = if d.icon.is_some() {
            "icono"
        } else {
            "sin icono"
        };
        println!("{:<28} {icono:<9} {path}", d.name);
    }
}
