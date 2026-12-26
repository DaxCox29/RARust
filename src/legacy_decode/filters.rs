//! Solo se reconocen firmas de filtros estándar. Nunca se ejecuta código
//! procedente del archivo. La caché conserva el tipo y la última longitud.
use super::{Bits, invalid, unsupported};
use crate::crc::Crc;
use crate::decoder::filters::{Output, Transform};
use std::io;

#[derive(Clone, Copy)]
enum Kind {
    Call,
    Branch,
    Delta,
}

fn number(bits: &mut Bits) -> io::Result<usize> {
    match bits.read(2)? {
        0 => bits.read(4),
        1 => match bits.read(8)? {
            n @ 0..=15 => Ok(0xffff_ff00 | (n << 4) | bits.read(4)?),
            n => Ok(n),
        },
        2 => bits.read(16),
        _ => bits.read(32),
    }
}

fn identify(bits: &mut Bits) -> io::Result<Kind> {
    let n = number(bits)?;
    if n == 0 || n > 65535 {
        return Err(invalid("Tamaño de filtro RAR 3/4 inválido"));
    }
    let mut signature = Crc::default();
    for _ in 0..n {
        signature.update(&[bits.read(8)? as u8]);
    }
    match (n, signature.0) {
        (53, 0xad57_6887) => Ok(Kind::Call),
        (57, 0x3cd7_e57e) => Ok(Kind::Branch),
        (29, 0x0e06_077d) => Ok(Kind::Delta),
        _ => Err(unsupported("filtro RARVM de RAR 3/4")),
    }
}

#[derive(Default)]
pub(super) struct Filters {
    programs: Vec<(Kind, usize)>,
    last: usize,
}

impl Filters {
    pub(super) fn read(&mut self, bits: &mut Bits, out: &mut Output) -> io::Result<()> {
        let flags = bits.read(8)?;
        let count = match flags & 7 {
            6 => 7 + bits.read(8)?,
            7 => bits.read(16)?,
            n => n + 1,
        };
        let mut packet = Vec::with_capacity(count);
        for _ in 0..count {
            packet.push(bits.read(8)? as u8);
        }
        let mut input = &packet[..];
        let mut payload = Bits::new(&mut input);
        if flags & 0x80 != 0 {
            let index = number(&mut payload)?;
            if index == 0 {
                self.programs.clear();
            }
            self.last = index.saturating_sub(1);
        }
        if self.last > self.programs.len() || self.last >= 8192 {
            return Err(invalid("Índice de filtro RAR 3/4 fuera de rango"));
        }
        let known = self.programs.get(self.last).copied();
        let start = number(&mut payload)? as u64 + if flags & 0x40 != 0 { 258 } else { 0 };
        let length = if flags & 0x20 != 0 {
            number(&mut payload)?
        } else {
            known
                .ok_or_else(|| invalid("Falta la longitud del filtro RAR 3/4"))?
                .1
        };
        if length > 0x40000 {
            return Err(invalid("Región de filtro RAR 3/4 demasiado grande"));
        }
        let mut registers = [0; 7];
        if flags & 0x10 != 0 {
            let mask = payload.read(7)?;
            for (i, value) in registers.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    *value = number(&mut payload)?;
                }
            }
        }
        let kind = if let Some((kind, _)) = known {
            self.programs[self.last].1 = length;
            kind
        } else {
            let kind = identify(&mut payload)?;
            self.programs.push((kind, length));
            kind
        };
        if flags & 8 != 0 {
            return Err(unsupported("filtro RARVM con datos globales"));
        }
        let transform = match kind {
            Kind::Call => Transform::X86 { jumps: false },
            Kind::Branch => Transform::X86 { jumps: true },
            Kind::Delta if (1..=1024).contains(&registers[0]) => Transform::Delta(registers[0]),
            Kind::Delta => return Err(invalid("Canales delta RAR 3/4 fuera de rango")),
        };
        out.schedule(start, length as u64, transform)
    }
}
