//! Cálculo puro de estadísticas locales de lectura (tiempo aproximado y páginas vistas).

use woffices_store::ReadingStatsRecord;

/// Umbral de permanencia en una página para contarla como leída.
const PAGE_DWELL_SECS: f32 = 2.0;
/// Tope por fotograma al acumular tiempo para no sumar pausas del sistema.
const MAX_FRAME_DT_SECS: f32 = 1.0;

/// Resumen agregado de todas las sesiones guardadas en el catálogo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadingSummary {
    pub total_pages_read: u64,
    pub total_seconds: u64,
}

/// Marca el bit de `page` (base 0) en el mapa de bits.
pub fn mark_page(bitmap: &mut Vec<u8>, page: usize) {
    let byte_idx = page / 8;
    let bit_mask = 1_u8 << (page % 8);
    if bitmap.len() <= byte_idx {
        bitmap.resize(byte_idx + 1, 0);
    }
    bitmap[byte_idx] |= bit_mask;
}

/// Une `src` sobre `dst` con `OR` bit a bit para no duplicar páginas entre sesiones.
pub fn merge_bitmaps(dst: &mut Vec<u8>, src: &[u8]) {
    if dst.len() < src.len() {
        dst.resize(src.len(), 0);
    }
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        *d |= *s;
    }
}

/// Cuenta cuántas páginas distintas están marcadas en `bitmap`.
#[must_use]
pub fn count_pages(bitmap: &[u8]) -> u64 {
    bitmap.iter().map(|b| u64::from(b.count_ones())).sum()
}

/// Calcula los totales agregados a partir de los registros del catálogo.
#[must_use]
pub fn summarize_stats(records: &[ReadingStatsRecord]) -> ReadingSummary {
    let mut summary = ReadingSummary::default();
    for record in records {
        summary.total_seconds = summary.total_seconds.saturating_add(record.seconds_read);
        summary.total_pages_read = summary
            .total_pages_read
            .saturating_add(count_pages(&record.pages_seen));
    }
    summary
}

/// Acumulador efímero de la sesión de lectura abierta en el lector.
#[derive(Clone, Debug, Default)]
pub struct ReadingSession {
    pub document_id: Option<String>,
    pub seconds_read: u64,
    frac_secs: f32,
    pub pages_seen: Vec<u8>,
    pub dirty: bool,
    tracked_page: Option<usize>,
    dwell_secs: f32,
}

impl ReadingSession {
    pub fn reset_for(&mut self, document_id: Option<String>) {
        self.document_id = document_id;
        self.seconds_read = 0;
        self.frac_secs = 0.0;
        self.pages_seen.clear();
        self.dirty = false;
        self.tracked_page = None;
        self.dwell_secs = 0.0;
    }

    /// Avanza el reloj de lectura si la ventana tiene foco y hubo interacción reciente.
    pub fn tick(
        &mut self,
        dt_secs: f32,
        focused: bool,
        recently_active: bool,
        current_page: usize,
        right_page: Option<usize>,
    ) {
        if !focused || !recently_active || self.document_id.is_none() {
            return;
        }
        let dt = dt_secs.clamp(0.0, MAX_FRAME_DT_SECS);
        self.frac_secs += dt;
        if self.frac_secs >= 1.0 {
            let whole = self.frac_secs.floor() as u64;
            self.frac_secs -= whole as f32;
            self.seconds_read = self.seconds_read.saturating_add(whole);
            self.dirty = true;
        }

        if self.tracked_page == Some(current_page) {
            self.dwell_secs += dt;
            if self.dwell_secs >= PAGE_DWELL_SECS {
                let before = count_pages(&self.pages_seen);
                mark_page(&mut self.pages_seen, current_page);
                if let Some(rp) = right_page {
                    mark_page(&mut self.pages_seen, rp);
                }
                if count_pages(&self.pages_seen) > before {
                    self.dirty = true;
                }
            }
        } else {
            self.tracked_page = Some(current_page);
            self.dwell_secs = 0.0;
        }
    }

    /// Fusiona la sesión actual con el registro persistido y devuelve el resultado.
    pub fn merge_into_record(
        &self,
        existing: Option<ReadingStatsRecord>,
    ) -> Option<ReadingStatsRecord> {
        let doc_id = self.document_id.clone()?;
        let mut record = existing.unwrap_or_else(|| ReadingStatsRecord {
            document_id: doc_id,
            seconds_read: 0,
            pages_seen: Vec::new(),
        });
        record.seconds_read = record.seconds_read.saturating_add(self.seconds_read);
        merge_bitmaps(&mut record.pages_seen, &self.pages_seen);
        Some(record)
    }

    /// Limpia los deltas ya volcados a disco.
    pub fn mark_flushed(&mut self) {
        self.seconds_read = 0;
        self.pages_seen.clear();
        self.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marking_same_page_twice_does_not_double_count() {
        let mut map = Vec::new();
        mark_page(&mut map, 0);
        mark_page(&mut map, 0);
        mark_page(&mut map, 9);
        assert_eq!(count_pages(&map), 2);
    }

    #[test]
    fn merging_two_sessions_deduplicates_pages() {
        let mut s1 = ReadingSession::default();
        s1.reset_for(Some("doc-1".to_owned()));
        mark_page(&mut s1.pages_seen, 1);
        mark_page(&mut s1.pages_seen, 2);
        s1.seconds_read = 15;

        let merged1 = s1.merge_into_record(None).expect("record");
        assert_eq!(count_pages(&merged1.pages_seen), 2);
        assert_eq!(merged1.seconds_read, 15);

        let mut s2 = ReadingSession::default();
        s2.reset_for(Some("doc-1".to_owned()));
        mark_page(&mut s2.pages_seen, 2);
        mark_page(&mut s2.pages_seen, 3);
        s2.seconds_read = 20;

        let merged2 = s2.merge_into_record(Some(merged1)).expect("record");
        assert_eq!(count_pages(&merged2.pages_seen), 3);
        assert_eq!(merged2.seconds_read, 35);
    }

    #[test]
    fn tick_requires_focus_and_dwell_time() {
        let mut session = ReadingSession::default();
        session.reset_for(Some("doc-1".to_owned()));

        // Sin foco no suma.
        session.tick(1.0, false, true, 0, None);
        assert_eq!(session.seconds_read, 0);

        // Con foco y permanencia de 2s marca página actual y derecha (si hay).
        session.tick(0.8, true, true, 4, Some(5));
        assert_eq!(count_pages(&session.pages_seen), 0);
        session.tick(0.8, true, true, 4, Some(5));
        session.tick(0.8, true, true, 4, Some(5));
        session.tick(0.8, true, true, 4, Some(5));
        assert_eq!(count_pages(&session.pages_seen), 2);
        assert_eq!(session.seconds_read, 3);
    }
}
