//! Contenedor clásico RAR 3/4. Cada cabecera lleva un tamaño de 16 bits y
//! los 16 bits bajos del CRC32 de sus campos, a partir del tipo de bloque.
use super::*;

fn byte(src: &mut &[u8]) -> io::Result<u8> {
    Ok(take_bytes(src, 1)?[0])
}

fn word(src: &mut &[u8]) -> io::Result<u16> {
    Ok(u16::from_le_bytes(take_bytes(src, 2)?.try_into().unwrap()))
}

/// El nombre alternativo aporta los bytes bajos de los tramos repetidos.
/// Los índices de salida cuentan unidades UTF-16, incluso para pares sustitutos.
fn unicode(base: &[u8], mut encoded: &[u8]) -> io::Result<String> {
    let high = byte(&mut encoded)?;
    let mut units = Vec::new();
    while !encoded.is_empty() {
        let modes = byte(&mut encoded)?;
        for shift in [6, 4, 2, 0] {
            if encoded.is_empty() && shift != 6 {
                break;
            }
            match (modes >> shift) & 3 {
                0 => units.push(u16::from(byte(&mut encoded)?)),
                1 => units.push(u16::from_le_bytes([byte(&mut encoded)?, high])),
                2 => units.push(word(&mut encoded)?),
                _ => {
                    let run = byte(&mut encoded)?;
                    let (add, hi) = if run & 128 != 0 {
                        (byte(&mut encoded)?, high)
                    } else {
                        (0, 0)
                    };
                    let end = units.len() + usize::from(run & 127) + 2;
                    let source = base
                        .get(units.len()..end)
                        .ok_or_else(|| invalid("Referencia Unicode fuera del nombre RAR"))?;
                    units.extend(
                        source
                            .iter()
                            .map(|b| u16::from_le_bytes([b.wrapping_add(add), hi])),
                    );
                }
            }
        }
    }
    String::from_utf16(&units).map_err(|_| invalid("Nombre RAR con UTF-16 incorrecto"))
}

fn filename(raw: &[u8], has_unicode: bool) -> io::Result<String> {
    let name = if has_unicode && let Some(pos) = raw.iter().position(|&b| b == 0) {
        unicode(&raw[..pos], &raw[pos + 1..])?
    } else {
        std::str::from_utf8(raw)
            .map_err(|_| unsupported("codificación de nombre RAR distinta de UTF-8 o Unicode"))?
            .to_owned()
    };
    Ok(name.replace('\\', "/"))
}

/// La hora DOS carece de zona. El escritor y el lector la interpretan como UTC.
fn dos_time(value: u32, odd: bool) -> Option<u32> {
    let year = 1980 + (value >> 25);
    let month = ((value >> 21) & 15) as usize;
    let day = (value >> 16) & 31;
    let hour = (value >> 11) & 31;
    let min = (value >> 5) & 63;
    let sec = (value & 31) * 2 + u32::from(odd);
    let leap = |y: u32| u32::from(y.is_multiple_of(4) && y != 2100);
    let months = [31, 28 + leap(year), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let index = month.checked_sub(1)?;
    if day == 0 || day > *months.get(index)? || hour >= 24 || min >= 60 || sec >= 60 {
        return None;
    }
    let years: u32 = (1970..year).map(|y| 365 + leap(y)).sum();
    let days = years + months[..index].iter().sum::<u32>() + day - 1;
    days.checked_mul(86400)?
        .checked_add(hour * 3600 + min * 60 + sec)
}

fn file_entry(mut data: &[u8], flags: u16, offset: u64, src: &mut impl Read) -> io::Result<Entry> {
    if flags & 3 != 0 {
        return Err(unsupported("archivo dividido en volúmenes"));
    }
    if flags & 0x404 != 0 {
        return Err(unsupported("archivo RAR con contraseña"));
    }
    if flags & 0x8000 == 0 {
        return Err(invalid("Falta el indicador de tamaño de datos RAR"));
    }
    let mut packed = u64::from(u32le(&mut data)?);
    let mut size = u64::from(u32le(&mut data)?);
    let host = byte(&mut data)?;
    let crc = u32le(&mut data)?;
    let time = u32le(&mut data)?;
    let version = byte(&mut data)?;
    let method = match byte(&mut data)? {
        n @ 0x30..=0x35 => n - 0x30,
        _ => return Err(unsupported("método de compresión RAR clásico desconocido")),
    };
    let length = word(&mut data)?;
    let attrs = u32le(&mut data)?;
    if flags & 0x100 != 0 {
        packed |= u64::from(u32le(&mut data)?) << 32;
        size |= u64::from(u32le(&mut data)?) << 32;
    }
    if size == u64::MAX || (size == u64::from(u32::MAX) && flags & 0x100 == 0) {
        return Err(unsupported("tamaño original desconocido"));
    }
    let name = filename(take_bytes(&mut data, length.into())?, flags & 0x200 != 0)?;
    let mut odd = false;
    if flags & 0x1000 != 0 {
        let times = word(&mut data)?;
        for shift in [12, 8, 4, 0] {
            let mode = (times >> shift) & 15;
            if mode & 8 != 0 {
                if shift == 12 {
                    odd = mode & 4 != 0;
                } else {
                    take_bytes(&mut data, 4)?;
                }
                take_bytes(&mut data, u64::from(mode & 3))?;
            }
        }
    }
    let power = (flags >> 5) & 7;
    let unix_type = if host == 3 { attrs & 0o170000 } else { 0 };
    if !matches!(unix_type, 0 | 0o040000 | 0o100000 | 0o120000) {
        return Err(unsupported("dispositivo Unix"));
    }
    let directory = power == 7 || unix_type == 0o040000 || (host <= 2 && attrs & 0x10 != 0);
    if directory && (size != 0 || packed != 0 || unix_type == 0o120000) {
        return Err(invalid("Directorio RAR con datos o enlace"));
    }
    if method == 0 && size != packed {
        return Err(invalid("Tamaños incompatibles en entrada sin compresión"));
    }
    if method != 0 && !(29..=49).contains(&version) {
        return Err(unsupported("versión de compresión distinta de RAR 3/4"));
    }
    // El destino de un enlace Unix clásico ocupa el área de datos. Leerlo
    // aquí permite validar el índice completo antes de crear ninguna ruta.
    let link = if unix_type == 0o120000 {
        if method != 0 || packed > 4096 {
            return Err(unsupported("enlace RAR comprimido o demasiado largo"));
        }
        let mut bytes = vec![0; packed as usize];
        src.read_exact(&mut bytes)?;
        if Crc::of(&bytes) != crc {
            return Err(invalid("CRC32 del enlace RAR incorrecto"));
        }
        Some(String::from_utf8(bytes).map_err(|_| invalid("Destino de enlace sin UTF-8"))?)
    } else {
        None
    };
    Ok(Entry {
        name,
        hidden: host <= 2 && attrs & 2 != 0,
        directory,
        link,
        size,
        packed,
        method,
        offset,
        classic_header_len: 0,
        format: crate::Format::Classic,
        extended: false,
        crc: Some(crc),
        modified: dos_time(time, odd),
        dictionary: 65536 << power.min(6),
        solid: flags & 0x10 != 0,
    })
}

pub(super) fn open(
    mut src: BufReader<File>,
    size: u64,
    progress: &mut Progress<'_>,
) -> io::Result<Archive> {
    let mut entries = Vec::new();
    let mut names = Names::default();
    let mut summary = Summary {
        archive: size,
        ..Summary::default()
    };
    let mut main = false;
    loop {
        let mut fixed = [0u8; 7];
        src.read_exact(&mut fixed)?;
        let expected = u16::from_le_bytes([fixed[0], fixed[1]]);
        let kind = fixed[2];
        let flags = u16::from_le_bytes([fixed[3], fixed[4]]);
        let len = usize::from(u16::from_le_bytes([fixed[5], fixed[6]]));
        if len < fixed.len() {
            return Err(invalid("Cabecera RAR 3/4 demasiado corta"));
        }
        let mut header = vec![0; len - 2];
        header[..5].copy_from_slice(&fixed[2..]);
        src.read_exact(&mut header[5..])?;
        if Crc::of(&header) as u16 != expected {
            return Err(invalid("CRC de cabecera RAR 3/4 incorrecto"));
        }
        let mut body = &header[5..];
        let offset = src.stream_position()?;
        let packed = match kind {
            0x73 if !main && body.len() >= 6 => {
                if flags & 0x101 != 0 {
                    return Err(unsupported("archivo de varios volúmenes"));
                }
                if flags & 0x80 != 0 {
                    return Err(unsupported("cabeceras RAR cifradas"));
                }
                main = true;
                0
            }
            _ if !main || kind == 0x73 => {
                return Err(invalid("Cabecera principal RAR 3/4 incorrecta"));
            }
            0x74 => {
                let mut entry = file_entry(body, flags, offset, &mut src)?;
                entry.classic_header_len = len as u16;
                entry.register(&mut names, &mut summary)?;
                progress.scan(&entry.name);
                let packed = entry.packed;
                entries.push(entry);
                packed
            }
            0x7b => {
                if flags & 1 != 0 {
                    return Err(unsupported("faltan volúmenes RAR"));
                }
                break;
            }
            0x75..=0x7a if flags & 0x8000 != 0 => {
                // Los bloques de servicio modernos también admiten tamaños de 64 bits.
                let mut packed = u64::from(u32le(&mut body)?);
                if kind == 0x7a && flags & 0x100 != 0 {
                    take_bytes(&mut body, 21)?;
                    packed |= u64::from(u32le(&mut body)?) << 32;
                }
                packed
            }
            0x75..=0x7a => 0,
            _ => return Err(unsupported("tipo de bloque RAR clásico desconocido")),
        };
        if packed > size.saturating_sub(offset) {
            return Err(invalid("Datos truncados en el archivo RAR 3/4"));
        }
        if packed > 0 {
            src.seek(SeekFrom::Start(offset + packed))?;
        }
    }
    Ok(Archive {
        src,
        entries,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_unicode_modes_and_separators() {
        let encoded = b"ab\\xxx\0\x04\xc6\x01\xf1\x10\xe5\x65";
        assert_eq!(filename(encoded, true).unwrap(), "ab/ñА日");
        assert_eq!(unicode(&[1, 2], &[4, 0xc0, 0x80, 15]).unwrap(), "АБ");
        assert!(unicode(b"x", &[4, 0xc0, 0]).is_err());
        assert!(unicode(b"x", &[0, 0x80, 0x12]).is_err());
    }

    #[test]
    fn utc_and_extended_second() {
        assert_eq!(dos_time(0x0021_0000, false), Some(315_532_800));
        let feb_29 = (2 << 21) | (29 << 16);
        assert_eq!(dos_time(20 << 25 | feb_29, true), Some(951_782_401));
        assert_eq!(dos_time(120 << 25 | feb_29, false), None);
        assert_eq!(dos_time(0, false), None);
    }

    #[test]
    fn large_solid_entry() {
        let mut fields = [0u8; 34];
        fields[0] = 11;
        fields[4] = 22;
        fields[17..20].copy_from_slice(&[29, 0x33, 1]);
        fields[25] = 1;
        fields[29] = 2;
        fields[33] = b'x';
        let entry = file_entry(&fields, 0x8150, 42, &mut io::empty()).unwrap();
        assert_eq!(entry.packed, (1 << 32) + 11);
        assert_eq!(entry.size, (2 << 32) + 22);
        assert_eq!(entry.dictionary, 262144);
        assert!(entry.solid);
        assert!(file_entry(&fields, 0x8154, 42, &mut io::empty()).is_err());
        assert!(file_entry(&fields, 0x8151, 42, &mut io::empty()).is_err());
    }

    #[test]
    fn verifies_stored_symlink() {
        let mut fields = [0u8; 26];
        fields[0] = 3;
        fields[4] = 3;
        fields[8] = 3;
        fields[9..13].copy_from_slice(&Crc::of(b"abc").to_le_bytes());
        fields[17..20].copy_from_slice(&[20, 0x30, 1]);
        fields[21..25].copy_from_slice(&0o120777u32.to_le_bytes());
        fields[25] = b'x';
        let entry = file_entry(&fields, 0x8000, 42, &mut &b"abc"[..]).unwrap();
        assert_eq!(entry.link.as_deref(), Some("abc"));
        assert!(file_entry(&fields, 0x8000, 42, &mut &b"bad"[..]).is_err());
    }
}
