use std::fmt;

use serde::{Deserialize, Serialize};

/// Identificador estable de un documento.
///
/// En producción se rellena con un UUID v7; el tipo no impone el formato para
/// que los tests y las migraciones puedan usar identificadores legibles.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DocumentId(String);

impl DocumentId {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DocumentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Estado de ingesta de un documento, alineado con `documents.status`.
///
/// Se serializa en `snake_case` para conservar los valores que el catálogo de
/// M1 ya persistía como cadena. El enum es exhaustivo a propósito: la UI debe
/// representar cada estado y un `_` ocultaría estados nuevos sin diseño.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentStatus {
    Pending,
    Extracting,
    Ready,
    Failed,
    Missing,
    Stale,
}

impl DocumentStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Extracting => "extracting",
            Self::Ready => "ready",
            Self::Failed => "failed",
            Self::Missing => "missing",
            Self::Stale => "stale",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "extracting" => Some(Self::Extracting),
            "ready" => Some(Self::Ready),
            "failed" => Some(Self::Failed),
            "missing" => Some(Self::Missing),
            "stale" => Some(Self::Stale),
            _ => None,
        }
    }
}

impl fmt::Display for DocumentStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
