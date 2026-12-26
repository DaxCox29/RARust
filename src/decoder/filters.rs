//! Las referencias LZ apuntan al flujo previo a los filtros. Solo se transforma
//! la copia que se escribe en destino, sin alterar el diccionario.
use super::{Bits, invalid};
use crate::unsupported;
use std::collections::VecDeque;
use std::io::{self, Write};

pub(crate) enum Transform {
    Delta(usize),
    X86 { jumps: bool },
    Arm,
}

impl Transform {
    pub(crate) fn apply(&self, data: &mut [u8], start: u64) {
        match *self {
            Self::Delta(channels) => {
                let original = data.to_vec();
                let mut encoded = original.into_iter();
                for channel in 0..channels {
                    let mut last = 0u8;
                    for byte in data.iter_mut().skip(channel).step_by(channels) {
                        last = last.wrapping_sub(encoded.next().unwrap());
                        *byte = last;
                    }
                }
            }
            Self::X86 { jumps } => {
                const RANGE: u32 = 1 << 24;
                let mut i = 0;
                while i + 5 <= data.len() {
                    let opcode = data[i];
                    i += 1;
                    if opcode == 0xe8 || (jumps && opcode == 0xe9) {
                        let position = (start.wrapping_add(i as u64) as u32) % RANGE;
                        let address = u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
                        let relative = if address < RANGE {
                            address.wrapping_sub(position)
                        } else if address.checked_add(position).is_none() {
                            address.wrapping_add(RANGE)
                        } else {
                            address
                        };
                        data[i..i + 4].copy_from_slice(&relative.to_le_bytes());
                        i += 4;
                    }
                }
            }
            Self::Arm => {
                for (i, word) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    if word[3] == 0xeb {
                        let absolute = u32::from_le_bytes([word[0], word[1], word[2], 0]);
                        let offset = ((start / 4) as u32).wrapping_add(i as u32);
                        word[..3]
                            .copy_from_slice(&absolute.wrapping_sub(offset).to_le_bytes()[..3]);
                    }
                }
            }
        }
    }
}

struct Region {
    start: u64,
    end: u64,
    transform: Transform,
}

pub(crate) struct Output<'a> {
    writer: &'a mut dyn Write,
    expected: u64,
    produced: u64,
    buffer: Vec<u8>,
    filters: VecDeque<Region>,
}

fn number(bits: &mut Bits) -> io::Result<u64> {
    let count = bits.read(2)? + 1;
    let mut value = 0;
    for i in 0..count {
        value |= (bits.read(8)? as u64) << (i * 8);
    }
    Ok(value)
}

impl<'a> Output<'a> {
    const FLUSH_SIZE: usize = 64 * 1024;

    pub(crate) fn new(writer: &'a mut dyn Write, expected: u64) -> Self {
        Self {
            writer,
            expected,
            produced: 0,
            buffer: Vec::new(),
            filters: VecDeque::new(),
        }
    }

    pub(super) fn filter(&mut self, bits: &mut Bits) -> io::Result<()> {
        let offset = number(bits)?;
        let length = number(bits)?;
        let transform = match bits.read(3)? {
            0 => Transform::Delta(1 + bits.read(5)?),
            1 => Transform::X86 { jumps: false },
            2 => Transform::X86 { jumps: true },
            3 => Transform::Arm,
            _ => return Err(unsupported("tipo de filtro RAR desconocido")),
        };
        self.schedule(offset, length, transform)
    }

    /// RAR 3/4 y RAR 5 codifican de forma distinta los filtros, pero aplican
    /// cada transformación sobre una región de la salida sin filtrar.
    pub(crate) fn schedule(
        &mut self,
        offset: u64,
        length: u64,
        transform: Transform,
    ) -> io::Result<()> {
        let start = self
            .produced
            .checked_add(offset)
            .ok_or_else(|| invalid("Posición de filtro fuera de rango"))?;
        let end = start
            .checked_add(length)
            .ok_or_else(|| invalid("Longitud de filtro fuera de rango"))?;
        if length == 0 || length > 4 * 1024 * 1024 || end > self.expected {
            return Err(invalid("Tamaño de filtro no admitido"));
        }
        if self.filters.len() >= 8192 || self.filters.back().is_some_and(|last| last.end > start) {
            return Err(invalid("Filtros solapados o demasiados filtros pendientes"));
        }
        if start == self.produced {
            self.flush()?;
        }
        self.filters.push_back(Region {
            start,
            end,
            transform,
        });
        Ok(())
    }

    pub(super) fn byte(&mut self, byte: u8) -> io::Result<()> {
        if self.produced == self.expected {
            return Err(invalid("Los datos exceden el tamaño declarado"));
        }
        self.produced += 1;
        self.buffer.push(byte);
        if let Some(first) = self.filters.front() {
            if self.produced == first.end {
                first.transform.apply(&mut self.buffer, first.start);
                self.filters.pop_front();
                return self.flush();
            }
            if self.produced > first.start {
                return Ok(());
            }
            if self.produced == first.start {
                return self.flush();
            }
        }
        if self.buffer.len() >= Self::FLUSH_SIZE {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.write_all(&self.buffer)?;
        self.buffer.clear();
        Ok(())
    }

    pub(crate) fn finish(mut self) -> io::Result<()> {
        if self.produced != self.expected || !self.filters.is_empty() {
            return Err(invalid("El tamaño descomprimido es menor al declarado"));
        }
        self.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_regions_are_isolated() {
        let mut bytes = Vec::new();
        let mut out = Output::new(&mut bytes, 8);
        // Desplazamiento 1, longitud 3, delta de un canal.
        let mut first = Bits::new(&[0, 0x40, 0x30, 0], 28);
        out.filter(&mut first).unwrap();
        // Un segundo filtro adyacente y otro, inválido, que se solapa con él.
        out.filter(&mut Bits::new(&[1, 0, 0x30, 0], 28)).unwrap();
        assert!(out.filter(&mut Bits::new(&[1, 0, 0x30, 0], 28)).is_err());
        for byte in [0xff, 255, 255, 255, 254, 254, 254, 0x44] {
            out.byte(byte).unwrap();
        }
        out.finish().unwrap();
        assert_eq!(bytes, [0xff, 1, 2, 3, 2, 4, 6, 0x44]);
    }

    #[test]
    fn transforms() {
        let mut bytes = [255, 254, 246, 236, 226];
        Transform::Delta(2).apply(&mut bytes, 0);
        assert_eq!(bytes, [1, 20, 3, 50, 13]);
        let mut branch = [5, 0, 0, 0xeb];
        Transform::Arm.apply(&mut branch, 8);
        assert_eq!(branch, [3, 0, 0, 0xeb]);
        let mut call = [0xe9, 9, 0, 0, 0];
        Transform::X86 { jumps: true }.apply(&mut call, 2);
        assert_eq!(call, [0xe9, 6, 0, 0, 0]);
    }
}
