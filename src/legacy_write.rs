//! Escritura de RAR 3/4 no sólido con cabeceras de tamaño fijo por entrada.
//! La selección entre LZ y almacenamiento se hace por fichero completo.

mod lz;

use crate::crc::Crc;
use crate::invalid;
use crate::write::Source;
use std::io::{self, Write};

pub(crate) fn encode(bytes: &[u8], last: bool) -> Vec<u8> {
    lz::encode(bytes, last)
}

pub(crate) fn begin(dst: &mut impl Write) -> io::Result<()> {
    dst.write_all(b"Rar!\x1a\x07\x00")?;
    header(dst, 0x73, 0, &[0; 6])
}

pub(crate) fn end(dst: &mut impl Write) -> io::Result<()> {
    header(dst, 0x7b, 0x4000, &[])
}

/// DOS representa la fecha con años desde 1980 y segundos de dos en dos.
/// Usamos UTC para producir el mismo campo en cualquier zona horaria.
fn dos_time(seconds: u64) -> u32 {
    let seconds = seconds.clamp(315_532_800, 4_354_819_199);
    let mut days = (seconds - 315_532_800) / 86400;
    let mut year = 1980;
    let leap = |year: u32| year.is_multiple_of(4) && year != 2100;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let mut month = 1;
    for n in [
        31,
        28 + u64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ] {
        if days < n {
            break;
        }
        days -= n;
        month += 1;
    }
    let time = (seconds % 86400) as u32;
    ((year - 1980) << 25)
        | (month << 21)
        | ((days as u32 + 1) << 16)
        | ((time / 3600) << 11)
        | ((time / 60 % 60) << 5)
        | ((time % 60) / 2)
}

fn header(dst: &mut impl Write, kind: u8, flags: u16, body: &[u8]) -> io::Result<()> {
    let size = u16::try_from(7 + body.len())
        .map_err(|_| invalid("Cabecera RAR clásica demasiado larga"))?;
    let mut buf = Vec::with_capacity(size.into());
    buf.push(kind);
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&size.to_le_bytes());
    buf.extend_from_slice(body);
    dst.write_all(&(Crc::of(&buf) as u16).to_le_bytes())?;
    dst.write_all(&buf)
}

pub(crate) fn file_header(
    dst: &mut impl Write,
    file: &Source,
    packed: u64,
    crc: u32,
) -> io::Result<()> {
    // El RAR clásico guarda el destino del enlace como datos sin comprimir.
    let target = file.link.as_deref().map(str::as_bytes);
    let (size, packed, crc) = match target {
        Some(bytes) => (bytes.len() as u64, bytes.len() as u64, Crc::of(bytes)),
        None => (file.size(), packed, crc),
    };
    let directory = file.metadata.is_dir();
    let name = file.name.replace('/', "\\");
    let name_len = u16::try_from(name.len())
        .map_err(|_| invalid("Nombre demasiado largo para RAR clásico"))?;
    let mut flags = 0x8000 | if directory { 0xe0 } else { 0x40 }; // diccionario de 256 KiB
    if !name.is_ascii() {
        flags |= 0x0200; // UTF-8 directo, sin nombre ANSI ni separador NUL.
    }
    let mtime = file.modified_seconds().unwrap_or(0);
    let mut body = Vec::with_capacity(33 + name.len());
    body.extend_from_slice(&(packed as u32).to_le_bytes());
    body.extend_from_slice(&(size as u32).to_le_bytes());
    body.push(3); // Unix
    body.extend_from_slice(&crc.to_le_bytes());
    body.extend_from_slice(&dos_time(mtime).to_le_bytes());
    body.push(29);
    body.push(if packed < size { 0x33 } else { 0x30 });
    body.extend_from_slice(&name_len.to_le_bytes());
    body.extend_from_slice(&file.mode().to_le_bytes());
    if size >= u64::from(u32::MAX) {
        flags |= 0x0100;
        body.extend_from_slice(&((packed >> 32) as u32).to_le_bytes());
        body.extend_from_slice(&((size >> 32) as u32).to_le_bytes());
    }
    body.extend_from_slice(name.as_bytes());
    header(dst, 0x74, flags, &body)?;
    if let Some(bytes) = target {
        dst.write_all(bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::dos_time;

    #[test]
    fn classic_times() {
        assert_eq!(dos_time(0), 0x00210000); // 1980-01-01
        assert_eq!(dos_time(951_782_400) >> 16, (20 << 9) | (2 << 5) | 29);
        assert_eq!(dos_time(4_107_542_400) >> 16, (120 << 9) | (3 << 5) | 1);
        assert_eq!(dos_time(u64::MAX), 0xff9fbf7d); // 2107-12-31 23:59:58
    }
}
