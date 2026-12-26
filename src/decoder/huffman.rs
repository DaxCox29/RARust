//! Códigos canónicos. Los 9 primeros bits resuelven los símbolos más frecuentes.
use super::{Bits, invalid};
use std::io;

const QUICK: usize = 9;
const MAX_BITS: usize = 15;

struct Level {
    first: usize,
    count: usize,
    base: usize,
}

struct Code {
    quick: [u16; 1 << QUICK],
    levels: [Level; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> io::Result<Self> {
        let mut levels = std::array::from_fn(|_| Level {
            first: 0,
            count: 0,
            base: 0,
        });
        for &length in lengths {
            if length != 0 {
                levels[length as usize].count += 1;
            }
        }
        // Orden canónico: primero la longitud y después el número de símbolo.
        let mut next = [0; MAX_BITS + 1];
        let (mut first, mut total) = (0, 0);
        for (n, level) in levels.iter_mut().enumerate().skip(1) {
            level.first = first;
            level.base = total;
            next[n] = total;
            total += level.count;
            first += level.count;
            if first > 1 << n {
                return Err(invalid("Tabla Huffman sobresaturada"));
            }
            first <<= 1;
        }

        let mut symbols = vec![0; total];
        let mut quick = [0; 1 << QUICK];
        for (symbol, &length) in lengths.iter().enumerate() {
            let n = length as usize;
            if n == 0 {
                continue;
            }
            let index = next[n];
            symbols[index] = symbol as u16;
            next[n] += 1;
            if n <= QUICK {
                let value = levels[n].first + index - levels[n].base;
                let span = 1 << (QUICK - n);
                quick[value * span..(value + 1) * span].fill(((symbol << 4) | n) as u16);
            }
        }
        Ok(Self {
            quick,
            levels,
            symbols,
        })
    }

    fn read(&self, bits: &mut Bits) -> io::Result<usize> {
        let prefix = bits.peek(MAX_BITS);
        let entry = self.quick[prefix >> (MAX_BITS - QUICK)] as usize;
        if entry != 0 {
            bits.skip(entry & 15)?;
            return Ok(entry >> 4);
        }
        for n in QUICK + 1..=MAX_BITS {
            let level = &self.levels[n];
            let value = prefix >> (MAX_BITS - n);
            let index = value.wrapping_sub(level.first);
            if index < level.count {
                bits.skip(n)?;
                return Ok(self.symbols[level.base + index] as usize);
            }
        }
        Err(invalid("Código Huffman inexistente"))
    }
}

pub(super) struct Tables {
    command: Code,
    distances: Code,
    low: Code,
    lengths: Code,
}

impl Tables {
    pub(super) fn read(bits: &mut Bits, extended: bool) -> io::Result<Self> {
        // Un alfabeto auxiliar de 20 símbolos codifica las longitudes de los cuatro árboles.
        let mut meta = [0; 20];
        let mut i = 0;
        while i < meta.len() {
            let n = bits.read(4)?;
            if n == 15 {
                let run = bits.read(4)?;
                if run > 0 {
                    i += run + 2;
                    continue;
                }
            }
            meta[i] = n as u8;
            i += 1;
        }
        let precode = Code::new(&meta)?;
        let low_start = 306 + if extended { 80 } else { 64 };
        let mut storage = [0u8; 306 + 80 + 16 + 44];
        let widths = &mut storage[..low_start + 16 + 44];
        let mut i = 0;
        while i < widths.len() {
            let symbol = precode.read(bits)?;
            if symbol < 16 {
                widths[i] = symbol as u8;
                i += 1;
                continue;
            }
            let length = if symbol & 1 == 0 {
                3 + bits.read(3)?
            } else {
                11 + bits.read(7)?
            };
            let value = if symbol >= 18 {
                0
            } else if i > 0 {
                widths[i - 1]
            } else {
                return Err(invalid("Repetición Huffman sin valor previo"));
            };
            let run = widths
                .get_mut(i..i + length)
                .ok_or_else(|| invalid("Repetición fuera de la tabla Huffman"))?;
            run.fill(value);
            i += length;
        }
        Ok(Self {
            command: Code::new(&widths[..306])?,
            distances: Code::new(&widths[306..low_start])?,
            low: Code::new(&widths[low_start..low_start + 16])?,
            lengths: Code::new(&widths[low_start + 16..])?,
        })
    }

    pub(super) fn command(&self, bits: &mut Bits) -> io::Result<usize> {
        self.command.read(bits)
    }

    pub(super) fn repeated_length(&self, bits: &mut Bits) -> io::Result<usize> {
        Self::length(self.lengths.read(bits)?, bits)
    }

    pub(super) fn length(slot: usize, bits: &mut Bits) -> io::Result<usize> {
        if slot < 8 {
            return Ok(2 + slot);
        }
        let n = (slot >> 2) - 1;
        Ok(2 + ((4 + (slot & 3)) << n) + bits.read(n)?)
    }

    pub(super) fn distance(&self, bits: &mut Bits) -> io::Result<usize> {
        let slot = self.distances.read(bits)?;
        if slot < 4 {
            return Ok(slot + 1);
        }
        let n = (slot >> 1) - 1;
        if n + 1 >= usize::BITS as usize {
            return Err(invalid("Distancia RAR incompatible con la plataforma"));
        }
        let extra = if n < 4 {
            bits.read(n)?
        } else {
            (bits.read(n - 4)? << 4) | self.low.read(bits)?
        };
        let base = (2 + (slot & 1)) << n;
        (base + extra)
            .checked_add(1)
            .ok_or_else(|| invalid("Distancia fuera de rango"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_prefixes_and_exact_end() {
        let code = Code::new(&[1, 2, 2]).unwrap();
        let mut bits = Bits::new(&[0b0101_1000], 5);
        for expected in [0, 1, 2] {
            assert_eq!(code.read(&mut bits).unwrap(), expected);
        }
        assert!(code.read(&mut bits).is_err());
        assert!(Code::new(&[1, 1, 1]).is_err());
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn rar7_distances_above_four_gib() {
        let mut widths = [0; 80];
        widths[64] = 1;
        widths[65] = 1;
        let tables = Tables {
            command: Code::new(&[]).unwrap(),
            distances: Code::new(&widths).unwrap(),
            low: Code::new(&[1, 1]).unwrap(),
            lengths: Code::new(&[]).unwrap(),
        };
        // Un bit de símbolo, 27 bits altos y un símbolo bajo.
        let mut first = Bits::new(&[0; 4], 29);
        assert_eq!(tables.distance(&mut first).unwrap(), (1 << 32) + 1);
        assert_eq!(first.pos, 29);
        let mut second = Bits::new(&[0x80, 0, 0, 0x18], 29);
        assert_eq!(tables.distance(&mut second).unwrap(), (3 << 31) + 18);
        assert_eq!(second.pos, 29);
    }

    #[test]
    fn long_prefix() {
        let code = Code::new(&[1, 15]).unwrap();
        let mut bits = Bits::new(&[0x80, 0], 15);
        assert_eq!(code.read(&mut bits).unwrap(), 1);
        assert!(code.read(&mut Bits::new(&[0x80, 0], 14)).is_err());
    }
}
