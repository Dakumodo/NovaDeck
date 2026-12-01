//! Lector mínimo del formato de texto:
//!
//! ```text
//! # comentario (también `;`)
//! [sección]
//! clave = valor
//! elemento suelto
//! ```
//!
//! Tolerante: nunca falla. La clave es lo anterior al **último** `=` (los valores nunca
//! llevan `=`, los nombres de ejecutable sí podrían).

/// Una sección con sus líneas útiles (sin vacías ni comentarios), en orden.
pub(crate) struct Section<'a> {
    pub name: &'a str,
    pub lines: Vec<&'a str>,
}

impl<'a> Section<'a> {
    /// Pares `clave = valor` de la sección.
    pub fn pairs(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        self.lines.iter().filter_map(|l| key_value(l))
    }

    /// Valor de la primera aparición de `key`.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.pairs().find(|&(k, _)| k == key).map(|(_, v)| v)
    }
}

/// Divide el texto en secciones. Lo anterior a la primera cabecera va a la sección `""`.
pub(crate) fn parse(text: &str) -> Vec<Section<'_>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text); // BOM del Bloc de notas
    let mut sections = vec![Section {
        name: "",
        lines: Vec::new(),
    }];
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            sections.push(Section {
                name: name.trim(),
                lines: Vec::new(),
            });
        } else if let Some(current) = sections.last_mut() {
            current.lines.push(line);
        }
    }
    sections
}

/// `clave = valor` → `(clave, valor)` sin espacios a los lados.
pub(crate) fn key_value(line: &str) -> Option<(&str, &str)> {
    let i = line.rfind('=')?;
    let key = line[..i].trim();
    (!key.is_empty()).then(|| (key, line[i + 1..].trim()))
}

/// Número entero ajustado a `u8` (negativos → 0, enormes → 255).
pub(crate) fn number(value: &str) -> Option<u8> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .map(|n| n.clamp(0, 255) as u8)
}

/// `si`/`no` (y variantes habituales).
pub(crate) fn boolean(value: &str) -> Option<bool> {
    match value.trim().to_lowercase().as_str() {
        "si" | "sí" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

pub(crate) fn yes_no(b: bool) -> &'static str {
    if b { "si" } else { "no" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secciones_comentarios_y_bom() {
        let s = parse("\u{feff}suelto\n# c\n[a]\n x = 1 \n; c\n\n[ b ]\nlibre\ny=2\n");
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].name, "");
        assert_eq!(s[0].lines, ["suelto"]);
        assert_eq!(s[1].name, "a");
        assert_eq!(s[1].get("x"), Some("1"));
        assert_eq!(s[2].name, "b");
        assert_eq!(s[2].lines, ["libre", "y=2"]);
        assert_eq!(s[2].pairs().collect::<Vec<_>>(), [("y", "2")]);
    }

    #[test]
    fn clave_hasta_el_ultimo_igual() {
        assert_eq!(key_value("a=b.exe = chat"), Some(("a=b.exe", "chat")));
        assert_eq!(key_value("= 3"), None);
        assert_eq!(key_value("sin igual"), None);
        assert_eq!(key_value("x ="), Some(("x", "")));
    }

    #[test]
    fn numeros_y_booleanos() {
        assert_eq!(number(" 42 "), Some(42));
        assert_eq!(number("-5"), Some(0));
        assert_eq!(number("9999"), Some(255));
        assert_eq!(number("abc"), None);
        assert_eq!(boolean("Sí"), Some(true));
        assert_eq!(boolean("NO"), Some(false));
        assert_eq!(boolean("quizá"), None);
    }
}
