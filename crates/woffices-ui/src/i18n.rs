//! Base de internacionalización español / inglés (`RF-SIS-06`).
//!
//! El idioma activo se guarda en un [`AtomicU8`] para que las vistas puedan
//! resolver cadenas estáticas sin pasar un contexto adicional por cada función
//! y sin asignar memoria en tiempo de render.

#[cfg(not(test))]
use std::sync::atomic::{AtomicU8, Ordering};

/// Idioma efectivo de la interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Locale {
    /// Español (idioma por defecto).
    #[default]
    Es = 0,
    /// Inglés.
    En = 1,
}

#[cfg(not(test))]
static LOCALE: AtomicU8 = AtomicU8::new(Locale::Es as u8);

#[cfg(test)]
std::thread_local! {
    static TEST_LOCALE: std::cell::Cell<Locale> = const { std::cell::Cell::new(Locale::Es) };
}

/// Devuelve el idioma activo de la interfaz.
#[must_use]
pub fn current_locale() -> Locale {
    #[cfg(test)]
    {
        TEST_LOCALE.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        match LOCALE.load(Ordering::Relaxed) {
            1 => Locale::En,
            _ => Locale::Es,
        }
    }
}

/// Cambia el idioma activo de la interfaz.
pub fn set_locale(locale: Locale) {
    #[cfg(test)]
    {
        TEST_LOCALE.with(|cell| cell.set(locale));
    }
    #[cfg(not(test))]
    {
        LOCALE.store(locale as u8, Ordering::Relaxed);
    }
}

/// `true` cuando la interfaz está en inglés.
#[must_use]
pub fn is_english() -> bool {
    current_locale() == Locale::En
}

/// Elige la cadena estática correspondiente al idioma activo.
#[must_use]
pub fn tr(es: &'static str, en: &'static str) -> &'static str {
    if is_english() { en } else { es }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_between_spanish_and_english() {
        set_locale(Locale::Es);
        assert_eq!(current_locale(), Locale::Es);
        assert_eq!(tr("Biblioteca", "Library"), "Biblioteca");

        set_locale(Locale::En);
        assert_eq!(current_locale(), Locale::En);
        assert_eq!(tr("Biblioteca", "Library"), "Library");

        set_locale(Locale::Es);
    }
}
