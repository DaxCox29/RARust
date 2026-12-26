//! El índice ya está validado. La selección nunca aporta rutas de escritura:
//! se escribe siempre el nombre de una entrada del archivo.
use super::{Entry, Summary};
use crate::invalid;
use std::collections::HashMap;
use std::io;

/// Las rutas se comparan literalmente, sin patrones ni conversión de mayúsculas.
#[derive(Clone, Copy)]
pub enum Selection<'a> {
    All,
    /// Cada nombre identifica una sola entrada, incluso si es una carpeta.
    Exact(&'a [String]),
    /// Incluye también los descendientes de las carpetas, incluso las implícitas.
    Include(&'a [String]),
}

impl Selection<'_> {
    fn resolve(self, entries: &[Entry]) -> io::Result<Vec<bool>> {
        let (names, recursive) = match self {
            Self::All => return Ok(vec![true; entries.len()]),
            Self::Exact(names) => (names, false),
            Self::Include(names) => (names, true),
        };
        if names.is_empty() || names.iter().any(String::is_empty) {
            return Err(invalid("Elige al menos un archivo o carpeta"));
        }
        let mut found: HashMap<&str, bool> = names.iter().map(|s| (s.as_str(), false)).collect();
        let mut selected = Vec::with_capacity(entries.len());
        for entry in entries {
            let mut include = false;
            let mut check = |path: &str| {
                if let Some(seen) = found.get_mut(path) {
                    *seen = true;
                    include = true;
                }
            };
            check(&entry.name);
            if recursive {
                for (pos, _) in entry.name.match_indices('/') {
                    check(&entry.name[..pos]);
                }
            }
            selected.push(include);
        }
        if found.values().any(|&present| !present) {
            return Err(invalid(
                "Faltan elementos de la selección en el archivo RAR",
            ));
        }
        Ok(selected)
    }
}

pub(super) struct Plan {
    /// Únicas entradas que se pueden escribir en el destino.
    pub(super) selected: Vec<bool>,
    /// Incluye además los datos previos de los que depende una entrada sólida.
    pub(super) needed: Vec<bool>,
}

impl Plan {
    pub(super) fn all(count: usize) -> Self {
        Self {
            selected: vec![true; count],
            needed: vec![true; count],
        }
    }

    pub(super) fn new(
        entries: &[Entry],
        summary: &mut Summary,
        selection: Selection<'_>,
        limit: u64,
    ) -> io::Result<Self> {
        let plan = if matches!(selection, Selection::All) {
            Self::all(entries.len())
        } else {
            let selected = selection.resolve(entries)?;
            let mut needed = selected.clone();
            *summary = Summary::default();
            // Los archivos almacenados, enlaces y directorios no actualizan el
            // diccionario. Retroceder solo hasta el comienzo de cada grupo LZ.
            let mut history = false;
            let mut preceding = 0u64;
            for (i, entry) in entries.iter().enumerate().rev() {
                if !entry.directory && entry.link.is_none() && entry.method != 0 {
                    needed[i] |= history;
                    history = needed[i] && entry.solid;
                }
                if needed[i] && !selected[i] {
                    preceding += entry.size;
                }
            }
            if preceding > limit {
                return Err(invalid(
                    "Los datos sólidos previos superan el límite de extracción",
                ));
            }
            for (entry, &write) in entries.iter().zip(&selected) {
                if write {
                    entry.count(summary)?;
                    // Evitar atribuir el tamaño de todo el RAR a una selección.
                    summary.archive += entry.packed;
                }
            }
            Self { selected, needed }
        };
        if summary.original > limit {
            return Err(invalid(format!(
                "El contenido supera el límite de extracción de {} MiB",
                limit >> 20
            )));
        }
        Ok(plan)
    }
}
