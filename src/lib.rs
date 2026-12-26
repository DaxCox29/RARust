//! Creación, lectura y verificación local de archivos RAR 3/4, 5 y 7.
#![forbid(unsafe_code)]

mod crc;
mod decoder;
mod encoder;
mod format;
mod legacy_decode;
mod legacy_write;
mod parallel;
mod paths;
mod progress;
mod read;
mod write;

use std::io::{self, ErrorKind};

pub use progress::{Progress, ProgressEvent, Stage};
pub use read::{
    Entry, Selection, extract, extract_progress, extract_selected_progress, extract_with, list,
    test, test_progress, test_with,
};
pub use write::{create, create_progress, create_with};

/// RAR 3 y 4 comparten cabeceras y formato de compresión.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub enum Format {
    Classic,
    #[default]
    Rar5,
    Rar7,
}

#[derive(Default, Debug, Clone)]
pub struct Summary {
    pub files: u64,
    pub directories: u64,
    /// Enlaces almacenados, incluidos los que solo se guardan como metadatos.
    pub links: u64,
    pub blocked_links: u64,
    pub first_blocked: Option<String>,
    pub first_blocked_absolute: bool,
    pub original: u64,
    pub archive: u64,
    /// Ficheros que no incluyen un CRC32 de datos.
    pub without_crc: u64,
    /// Se usó libarchive del sistema para leer PPMd clásico.
    pub system_reader: bool,
}

impl Summary {
    fn record_link(&mut self, name: &str, target: &str) -> bool {
        self.links += 1;
        if paths::restorable_link(name, target) {
            return true;
        }
        self.blocked_links += 1;
        if self.first_blocked.is_none() {
            self.first_blocked_absolute = target.starts_with('/');
            self.first_blocked = Some(format!("{name} → {target}"));
        }
        false
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message.into())
}

fn unsupported(message: &str) -> io::Error {
    io::Error::new(
        ErrorKind::Unsupported,
        format!("Función no admitida: {message}"),
    )
}

fn context(name: &str, err: io::Error) -> io::Error {
    io::Error::new(err.kind(), format!("{name}: {err}"))
}

#[cfg(test)]
mod tests;
