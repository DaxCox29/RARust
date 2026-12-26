//! Descompresión RAR 5 y 7, algoritmos de versión 0 y 1. Cada bloque delimita su propia
//! secuencia de bits. El diccionario y las tablas sobreviven entre entradas sólidas.
use crate::{encoder::BLOCK, invalid, parallel, unsupported};
use std::io::{self, Read, Write};

pub(crate) mod filters;
mod huffman;

use filters::Output;
use huffman::Tables;

struct Bits<'a> {
    bytes: &'a [u8],
    pos: usize,
    limit: usize,
}

impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8], limit: usize) -> Self {
        Self {
            bytes,
            pos: 0,
            limit,
        }
    }

    // Se puede consultar un prefijo incluso al final del bloque. skip comprueba
    // que el símbolo elegido no necesite ninguno de los bits de relleno.
    fn peek(&self, n: usize) -> usize {
        let tail = &self.bytes[self.pos / 8..];
        let word = if tail.len() >= 8 {
            u64::from_be_bytes(tail[..8].try_into().unwrap())
        } else {
            let mut padded = [0; 8];
            padded[..tail.len()].copy_from_slice(tail);
            u64::from_be_bytes(padded)
        };
        ((word << (self.pos % 8)) >> (64 - n)) as usize
    }

    fn skip(&mut self, n: usize) -> io::Result<()> {
        if n > self.limit - self.pos {
            return Err(invalid("Código truncado al final del bloque RAR"));
        }
        self.pos += n;
        Ok(())
    }

    fn read(&mut self, n: usize) -> io::Result<usize> {
        if n == 0 {
            return Ok(0);
        }
        let value = self.peek(n);
        self.skip(n)?;
        Ok(value)
    }
}

#[derive(Default)]
pub(crate) struct History {
    pub(crate) ring: Vec<u8>,
    pub(crate) size: usize,
    pub(crate) cursor: usize,
    pub(crate) recent: [usize; 4],
    pub(crate) previous: usize,
}

impl History {
    pub(crate) fn push(&mut self, byte: u8, out: &mut Output) -> io::Result<()> {
        out.byte(byte)?;
        if self.cursor == self.ring.len() {
            if self.ring.len() == self.ring.capacity() {
                let more = (self.size - self.ring.len())
                    .min(8 << 20)
                    .min(self.ring.len().max(4096));
                self.ring
                    .try_reserve_exact(more)
                    .map_err(|_| io::Error::other("No hay memoria para el diccionario RAR"))?;
            }
            self.ring.push(byte);
        } else {
            self.ring[self.cursor] = byte;
        }
        self.cursor += 1;
        if self.cursor == self.size {
            self.cursor = 0;
        }
        Ok(())
    }

    pub(crate) fn copy(&mut self, length: usize, out: &mut Output) -> io::Result<()> {
        let distance = self.recent[0];
        if length == 0 || distance == 0 || distance > self.ring.len() {
            return Err(invalid("Referencia fuera del diccionario RAR"));
        }
        // Las coincidencias pueden solaparse con la propia salida.
        for _ in 0..length {
            let source = if self.cursor >= distance {
                self.cursor - distance
            } else {
                self.size - (distance - self.cursor)
            };
            self.push(self.ring[source], out)?;
        }
        self.previous = length;
        Ok(())
    }

    fn run(
        &mut self,
        bits: &mut Bits,
        tables: &Tables,
        out: &mut Output,
        independent: bool,
    ) -> io::Result<()> {
        while bits.pos < bits.limit {
            match tables.command(bits)? {
                literal @ 0..=255 => self.push(literal as u8, out)?,
                256 if independent => {
                    return Err(unsupported("el filtro requiere decodificación secuencial"));
                }
                256 => out.filter(bits)?,
                // En un bloque aislado el último par podría estar en el bloque anterior.
                257 if self.previous == 0 && !independent => {}
                257 => self.copy(self.previous, out)?,
                recent @ 258..=261 => {
                    self.recent[..=recent - 258].rotate_right(1);
                    self.copy(tables.repeated_length(bits)?, out)?;
                }
                symbol => {
                    let mut length = Tables::length(symbol - 262, bits)?;
                    let distance = tables.distance(bits)?;
                    for threshold in [256, 8192, 262144] {
                        length += usize::from(distance > threshold);
                    }
                    self.recent.rotate_right(1);
                    self.recent[0] = distance;
                    self.copy(length, out)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Decoder {
    history: History,
    tables: Option<Tables>,
}

fn read_exact(input: &mut dyn Read, bytes: &mut [u8]) -> io::Result<()> {
    match input.read_exact(bytes) {
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            Err(invalid("Bloque comprimido RAR incompleto"))
        }
        result => result,
    }
}

pub(crate) const MAX_WINDOW: u64 = 8 << 30;

fn read_block(input: &mut dyn Read, data: &mut Vec<u8>, detached: bool) -> io::Result<(u8, usize)> {
    let mut header = [0; 2];
    read_exact(input, &mut header)?;
    let [flags, checksum] = header;
    let width = usize::from((flags >> 3) & 3) + 1;
    if width > 3 {
        return Err(invalid("Longitud de bloque RAR no admitida"));
    }
    let mut size = [0; 4];
    read_exact(input, &mut size[..width])?;
    if checksum != 0x5a ^ flags ^ size[0] ^ size[1] ^ size[2] {
        return Err(invalid("Control de cabecera de bloque RAR incorrecto"));
    }
    let len = u32::from_le_bytes(size) as usize;
    if len == 0 {
        return Err(invalid("Bloque RAR vacío"));
    }
    if detached && (len > BLOCK * 3 || flags & 0x80 == 0) {
        return Err(unsupported("bloque RAR dependiente"));
    }
    data.resize(len, 0);
    read_exact(input, data)?;
    let limit = 8 * (len - 1) + (flags & 7) as usize + 1;
    Ok((flags, limit))
}

/// Las tablas nuevas por sí solas no garantizan independencia. Cada tarea
/// comienza sin historial, exige la longitud exacta y rechaza los filtros.
/// Si necesita estado previo el llamante vuelve a leer en orden secuencial.
pub(crate) fn independent(
    input: &mut dyn Read,
    output: &mut dyn Write,
    size: u64,
    extended: bool,
    threads: usize,
) -> io::Result<()> {
    let total = size.div_ceil(BLOCK as u64);
    parallel::ordered(
        total,
        threads,
        |index| {
            let mut data = Vec::new();
            let (flags, limit) = read_block(input, &mut data, true)?;
            if (flags & 64 != 0) != (index + 1 == total) {
                return Err(unsupported("el tamaño del bloque no es fijo"));
            }
            let n = (size - index * BLOCK as u64).min(BLOCK as u64);
            Ok((data, limit, n))
        },
        |(data, limit, n)| {
            let mut bytes = Vec::with_capacity(n as usize);
            let mut bits = Bits::new(&data, limit);
            let tables = Tables::read(&mut bits, extended)?;
            let mut out = Output::new(&mut bytes, n);
            let mut history = History {
                size: BLOCK,
                ring: Vec::with_capacity(n as usize),
                ..History::default()
            };
            history
                .run(&mut bits, &tables, &mut out, true)
                .and_then(|()| out.finish())
                .map_err(|_| unsupported("se requiere el diccionario anterior"))?;
            Ok(bytes)
        },
        |block| output.write_all(&block),
    )
}

impl Decoder {
    /// El llamante limita input a los bytes comprimidos de una sola entrada.
    pub(crate) fn decode(
        &mut self,
        input: &mut dyn Read,
        output: &mut dyn Write,
        unpacked: u64,
        dictionary: usize,
        solid: bool,
        extended: bool,
    ) -> io::Result<()> {
        if dictionary == 0 || dictionary as u64 > MAX_WINDOW {
            return Err(unsupported("diccionario RAR fuera de rango (máx. 8 GiB)"));
        }
        if !solid {
            *self = Self::default();
            self.history.size = dictionary;
        } else if self.history.size != dictionary {
            return Err(invalid("Falta el diccionario previo de la entrada sólida"));
        }

        let mut data = Vec::new();
        let mut out = Output::new(output, unpacked);
        loop {
            let (flags, limit) = read_block(input, &mut data, false)?;
            let mut bits = Bits::new(&data, limit);
            if flags & 0x80 != 0 {
                self.tables = Some(Tables::read(&mut bits, extended)?);
            }
            let tables = self
                .tables
                .as_ref()
                .ok_or_else(|| invalid("Falta la tabla Huffman inicial"))?;
            self.history.run(&mut bits, tables, &mut out, false)?;
            if flags & 0x40 != 0 {
                break;
            }
        }
        if input.read(&mut [0])? != 0 {
            return Err(invalid(
                "Sobran datos comprimidos tras el último bloque RAR",
            ));
        }
        out.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_power_of_two_history_wraps() {
        let mut bytes = Vec::new();
        let mut history = History {
            size: 6,
            ..History::default()
        };
        let mut out = Output::new(&mut bytes, 23);
        for b in b"12345678" {
            history.push(*b, &mut out).unwrap();
        }
        history.recent[0] = 6;
        history.copy(15, &mut out).unwrap();
        out.finish().unwrap();
        assert_eq!(history.ring.len(), 6);
        assert_eq!(bytes, b"12345678345678345678345");
    }

    #[test]
    fn literal_stream_and_table_reuse() {
        // Tabla manual de dos literales: A=0, B=1. El preámbulo solo emplea
        // los símbolos 1 (un bit) y 19 (series de ceros).
        let block = [
            0xc5, 0x90, 15, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xb6, 0x3f, 0xff, 0xf3, 0x18,
        ];
        let mut decoder = Decoder::default();
        let mut output = Vec::new();
        decoder
            .decode(&mut &block[..], &mut output, 4, 131072, false, false)
            .unwrap();
        let continuation = [0x43, 0x18, 1, 0x90];
        decoder
            .decode(&mut &continuation[..], &mut output, 4, 131072, true, false)
            .unwrap();
        assert_eq!(output, b"ABBABAAB");

        for size in [3, 5] {
            assert!(
                decoder
                    .decode(&mut &block[..], &mut io::sink(), size, 131072, false, false)
                    .is_err()
            );
        }
        let padded = [&block[..], &[0]].concat();
        assert!(
            decoder
                .decode(&mut &padded[..], &mut io::sink(), 4, 131072, false, false)
                .is_err()
        );
    }

    #[test]
    fn copy_overlap_and_wrap() {
        let mut result = Vec::new();
        let mut out = Output::new(&mut result, 12);
        let mut history = History {
            size: 4,
            ..Default::default()
        };
        assert!(history.copy(2, &mut out).is_err());
        history.push(b'a', &mut out).unwrap();
        history.push(b'b', &mut out).unwrap();
        history.recent[0] = 2;
        history.copy(10, &mut out).unwrap();
        out.finish().unwrap();
        assert_eq!(result, b"abababababab");
    }

    #[test]
    fn malformed_blocks() {
        let mut decoder = Decoder::default();
        for bytes in [
            &[][..],
            &[0xc7, 0, 1, 0],
            &[0xc7, 0x9c, 1, 0],
            &[0x47, 0x1c, 1, 0],
        ] {
            assert!(
                decoder
                    .decode(&mut &bytes[..], &mut io::sink(), 0, 131072, false, false)
                    .is_err()
            );
        }
    }
}
