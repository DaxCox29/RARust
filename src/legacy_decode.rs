//! RAR 3/4, modo LZ (versión de descompresión 29). Los bloques terminan
//! con un símbolo explícito y la siguiente tabla comienza en un byte nuevo.
use crate::decoder::{History, filters::Output};
use crate::{invalid, unsupported};
use std::io::{self, BufRead, BufReader, Read, Write};

mod filters;
mod tables;

use filters::Filters;
use tables::Tables;

struct Bits<'a> {
    source: &'a mut dyn BufRead,
    word: u64,
    available: usize,
}

impl<'a> Bits<'a> {
    fn new(source: &'a mut dyn BufRead) -> Self {
        Self {
            source,
            word: 0,
            available: 0,
        }
    }

    fn read(&mut self, n: usize) -> io::Result<usize> {
        while self.available < n {
            let &byte = self
                .source
                .fill_buf()?
                .first()
                .ok_or_else(|| invalid("Flujo comprimido RAR 3/4 truncado"))?;
            self.source.consume(1);
            self.word = (self.word << 8) | u64::from(byte);
            self.available += 8;
        }
        self.available -= n;
        Ok(((self.word >> self.available) & ((1u64 << n) - 1)) as usize)
    }

    fn align(&mut self) {
        self.available = 0;
    }
}

#[derive(Default)]
pub(crate) struct LegacyDecoder {
    history: History,
    tables: Option<Tables>,
    reuse: bool,
    filters: Filters,
}

impl LegacyDecoder {
    /// Lee una única entrada, limitada por el tamaño comprimido de su cabecera.
    pub(crate) fn decode(
        &mut self,
        input: &mut dyn Read,
        output: &mut dyn Write,
        unpacked: u64,
        dictionary: usize,
        solid: bool,
    ) -> io::Result<()> {
        if !dictionary.is_power_of_two() || dictionary > 4 * 1024 * 1024 {
            return Err(unsupported("diccionario de RAR 3/4 fuera de rango"));
        }
        if !solid {
            *self = Self::default();
            self.history.size = dictionary;
        } else if self.history.size != dictionary {
            return Err(invalid("Falta el diccionario previo de RAR 3/4 sólido"));
        }
        let mut reader = BufReader::new(input);
        if unpacked == 0 && reader.fill_buf()?.is_empty() {
            return Ok(());
        }
        let mut bits = Bits::new(&mut reader);
        let mut out = Output::new(output, unpacked);
        if !self.reuse {
            self.tables = Some(Tables::read(&mut bits, self.tables.as_ref())?);
        }
        let history = &mut self.history;
        loop {
            let tables = self
                .tables
                .as_mut()
                .ok_or_else(|| invalid("Falta la tabla de RAR 3/4"))?;
            match tables.symbol(&mut bits)? {
                literal @ 0..=255 => history.push(literal as u8, &mut out)?,
                256 => {
                    if bits.read(1)? == 0 {
                        self.reuse = bits.read(1)? == 0;
                        break;
                    }
                    self.tables = Some(Tables::read(&mut bits, Some(tables))?);
                }
                257 => self.filters.read(&mut bits, &mut out)?,
                258 => {
                    if history.previous != 0 {
                        history.copy(history.previous, &mut out)?;
                    }
                }
                symbol @ 259..=262 => {
                    history.recent[..=symbol - 259].rotate_right(1);
                    history.copy(tables.repeated(&mut bits)?, &mut out)?;
                }
                symbol => {
                    let (length, distance) = if symbol <= 270 {
                        (2, tables::short_distance(symbol - 263, &mut bits)?)
                    } else {
                        let mut length = 3 + tables::length(symbol - 271, &mut bits)?;
                        let distance = tables.distance(&mut bits)?;
                        length += usize::from(distance >= 8192) + usize::from(distance >= 262144);
                        (length, distance)
                    };
                    history.recent.rotate_right(1);
                    history.recent[0] = distance;
                    history.copy(length, &mut out)?;
                }
            }
        }
        if !reader.fill_buf()?.is_empty() {
            return Err(invalid("Sobran datos tras el final del flujo RAR 3/4"));
        }
        out.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Flujo construido a mano. El alfabeto de dos bits representa A, fin,
    // repetición y copia corta. A + copia de dos A + repetición produce AAAAA.
    const FIVE: [u8; 20] = [
        8, 8, 0, 0, 0, 0, 0, 0, 0, 8, 182, 207, 219, 100, 140, 95, 182, 0, 201, 0,
    ];

    #[test]
    fn solid_dictionary_and_reused_tables() {
        let mut out = Vec::new();
        let mut decoder = LegacyDecoder::default();
        decoder
            .decode(&mut &FIVE[..], &mut out, 5, 65536, false)
            .unwrap();
        // La segunda entrada solo repite la última coincidencia del primer archivo.
        decoder
            .decode(&mut &[0x94][..], &mut out, 2, 65536, true)
            .unwrap();
        assert_eq!(out, b"AAAAAAA");
    }

    #[test]
    fn another_block_after_byte_alignment() {
        let mut data = FIVE.to_vec();
        data[19] = 0x80; // La marca de fin indica que hay otro bloque.
        data.extend_from_slice(&FIVE);
        let mut out = Vec::new();
        LegacyDecoder::default()
            .decode(&mut &data[..], &mut out, 10, 65536, false)
            .unwrap();
        assert_eq!(out, b"AAAAAAAAAA");
    }

    #[test]
    fn oversized_truncated_and_ppmd() {
        let mut decoder = LegacyDecoder::default();
        let mut decode = |mut stream: &[u8], size| {
            decoder.decode(&mut stream, &mut io::sink(), size, 65536, false)
        };
        for n in 0..FIVE.len() {
            assert!(decode(&FIVE[..n], 5).is_err());
        }
        assert!(decode(&FIVE, 4).is_err());
        assert!(decode(&FIVE, 6).is_err());
        assert!(decode(&[&FIVE[..], &[0]].concat(), 5).is_err());
        assert_eq!(
            decode(&[0x80], 5).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
}
