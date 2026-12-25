//! Estadísticas y evaluación de presupuestos para microbenchmarks sin deps.

use std::time::{Duration, Instant};

/// Resultado estadístico de una serie de iteraciones medidas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchStats {
    pub iterations: usize,
    pub total: Duration,
    pub min: Duration,
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub max: Duration,
}

impl BenchStats {
    /// Calcula percentiles a partir de una lista no vacía de duraciones.
    ///
    /// Devuelve `None` si `samples` está vacío.
    #[must_use]
    pub fn from_samples(samples: &mut [Duration]) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }
        samples.sort_unstable();
        let total = samples.iter().copied().sum();
        let min = samples[0];
        let max = samples[samples.len() - 1];
        Some(Self {
            iterations: samples.len(),
            total,
            min,
            p50: percentile(samples, 50),
            p95: percentile(samples, 95),
            p99: percentile(samples, 99),
            max,
        })
    }

    /// Ejecuta `warmup` rondas descartadas y luego `iterations` medidas.
    pub fn measure<F: FnMut()>(warmup: usize, iterations: usize, mut f: F) -> Option<Self> {
        for _ in 0..warmup {
            f();
        }
        let mut samples = Vec::with_capacity(iterations);
        for _ in 0..iterations {
            let start = Instant::now();
            f();
            samples.push(start.elapsed());
        }
        Self::from_samples(&mut samples)
    }
}

fn percentile(sorted: &[Duration], pct: usize) -> Duration {
    let last = sorted.len().saturating_sub(1);
    let idx = sorted
        .len()
        .saturating_mul(pct)
        .div_ceil(100)
        .saturating_sub(1)
        .min(last);
    sorted[idx]
}

/// Resultado frente a los umbrales de `docs/woffices-docs/06-calidad.md` §7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetVerdict {
    /// Dentro del objetivo.
    Pass,
    /// Por encima del objetivo pero debajo del límite de fallo.
    Warn,
    /// Supera el límite de fallo.
    Fail,
}

impl BudgetVerdict {
    /// Etiqueta compacta para la tabla de resultados.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }

    /// Evalúa una latencia (menor es mejor).
    #[must_use]
    pub const fn lower_is_better(value: Duration, target: Duration, fail_above: Duration) -> Self {
        if value.as_nanos() <= target.as_nanos() {
            Self::Pass
        } else if value.as_nanos() <= fail_above.as_nanos() {
            Self::Warn
        } else {
            Self::Fail
        }
    }

    /// Evalúa un caudal (mayor es mejor).
    #[must_use]
    pub fn higher_is_better(value: f64, target: f64, fail_below: f64) -> Self {
        if value >= target {
            Self::Pass
        } else if value >= fail_below {
            Self::Warn
        } else {
            Self::Fail
        }
    }
}

/// Formatea una duración con unidad legible (`µs`, `ms` o `s`).
#[must_use]
pub fn format_duration(duration: Duration) -> String {
    let micros = duration.as_secs_f64() * 1_000_000.0;
    if micros < 1_000.0 {
        format!("{micros:.1} µs")
    } else if micros < 1_000_000.0 {
        format!("{:.2} ms", micros / 1_000.0)
    } else {
        format!("{:.2} s", duration.as_secs_f64())
    }
}
