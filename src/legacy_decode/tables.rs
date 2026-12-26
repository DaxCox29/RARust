//! RAR 2.9–4.x. Las cuatro tablas comparten un encabezado diferencial.
//! Hay 299 comandos, 60 distancias, 17 sufijos y 28 longitudes de repetición.
use super::{Bits, invalid, unsupported};
use std::io;

const LEVELS: usize = 16;
const COUNT: usize = 299 + 60 + 17 + 28;

struct Alphabet {
    counts: [usize; LEVELS],
    order: Vec<u16>,
}

impl Alphabet {
    fn new(widths: &[u8]) -> io::Result<Self> {
        let mut counts = [0; LEVELS];
        for &width in widths {
            if width > 0 {
                counts[width as usize] += 1;
            }
        }
        let mut free = 1usize;
        let mut positions = [0; LEVELS];
        for width in 1..LEVELS {
            free = (free * 2)
                .checked_sub(counts[width])
                .ok_or_else(|| invalid("Tabla Huffman RAR 3/4 sobresaturada"))?;
            positions[width] = positions[width - 1] + counts[width - 1];
        }
        let mut order = vec![0; counts.iter().sum()];
        for (symbol, &width) in widths.iter().enumerate() {
            if width > 0 {
                let pos = &mut positions[width as usize];
                order[*pos] = symbol as u16;
                *pos += 1;
            }
        }
        Ok(Self { counts, order })
    }

    fn symbol(&self, bits: &mut Bits) -> io::Result<usize> {
        // A cada nivel restan los prefijos que no se usaron como hojas.
        // Leer solo lo necesario evita consumir el primer byte de otro bloque.
        let (mut index, mut base) = (0, 0);
        for &count in &self.counts[1..] {
            index = index * 2 + bits.read(1)?;
            if index < count {
                return Ok(self.order[base + index] as usize);
            }
            index -= count;
            base += count;
        }
        Err(invalid("Código Huffman RAR 3/4 desconocido"))
    }
}

fn preamble(bits: &mut Bits) -> io::Result<Alphabet> {
    let mut meta = [0u8; 20];
    let mut i = 0;
    while i < meta.len() {
        let width = bits.read(4)?;
        if width == 15 {
            let zeros = bits.read(4)?;
            if zeros != 0 {
                i += 2 + zeros;
                continue;
            }
        }
        meta[i] = width as u8;
        i += 1;
    }
    Alphabet::new(&meta)
}

pub(super) struct Tables {
    widths: [u8; COUNT],
    command: Alphabet,
    distance: Alphabet,
    suffix: Alphabet,
    length: Alphabet,
    last_low: usize,
    repeats: u8,
}

impl Tables {
    pub(super) fn read(bits: &mut Bits, previous: Option<&Self>) -> io::Result<Self> {
        bits.align();
        if bits.read(1)? == 1 {
            return Err(unsupported("bloque PPMd de RAR 3/4"));
        }
        let mut widths = match (bits.read(1)?, previous) {
            (1, Some(old)) => old.widths,
            _ => [0; COUNT],
        };
        let meta = preamble(bits)?;
        let mut i = 0;
        while i < COUNT {
            let value = meta.symbol(bits)?;
            if value < 16 {
                widths[i] = (widths[i] + value as u8) & 15;
                i += 1;
            } else {
                let fill = match (value, i) {
                    (18.., _) => 0,
                    (_, 0) => return Err(invalid("Falta la longitud anterior en RAR 3/4")),
                    _ => widths[i - 1],
                };
                let n = if value & 1 == 0 {
                    3 + bits.read(3)?
                } else {
                    11 + bits.read(7)?
                };
                widths
                    .get_mut(i..i + n)
                    .ok_or_else(|| invalid("Repetición fuera de la tabla RAR 3/4"))?
                    .fill(fill);
                i += n;
            }
        }
        Ok(Self {
            command: Alphabet::new(&widths[..299])?,
            distance: Alphabet::new(&widths[299..359])?,
            suffix: Alphabet::new(&widths[359..376])?,
            length: Alphabet::new(&widths[376..])?,
            widths,
            last_low: 0,
            repeats: 0,
        })
    }

    pub(super) fn symbol(&self, bits: &mut Bits) -> io::Result<usize> {
        self.command.symbol(bits)
    }

    pub(super) fn repeated(&self, bits: &mut Bits) -> io::Result<usize> {
        Ok(2 + length(self.length.symbol(bits)?, bits)?)
    }

    pub(super) fn distance(&mut self, bits: &mut Bits) -> io::Result<usize> {
        let slot = self.distance.symbol(bits)?;
        let (base, width) = match slot {
            0..=3 => return Ok(slot + 1),
            4..=35 => {
                let width = (slot >> 1) - 1;
                ((2 + (slot & 1)) << width, width)
            }
            36..=47 => ((slot - 32) << 16, 16),
            _ => ((slot - 44) << 18, 18),
        };
        if slot <= 9 {
            return Ok(1 + base + bits.read(width)?);
        }
        let high = bits.read(width - 4)?;
        // El símbolo 16 reutiliza el último sufijo en esta coincidencia y 15 más.
        if self.repeats > 0 {
            self.repeats -= 1;
        } else {
            match self.suffix.symbol(bits)? {
                16 => self.repeats = 15,
                value => self.last_low = value,
            }
        }
        Ok(1 + base + (high << 4) + self.last_low)
    }
}

pub(super) fn length(slot: usize, bits: &mut Bits) -> io::Result<usize> {
    if slot < 8 {
        return Ok(slot);
    }
    let width = (slot >> 2) - 1;
    Ok(((4 + (slot & 3)) << width) + bits.read(width)?)
}

pub(super) fn short_distance(slot: usize, bits: &mut Bits) -> io::Result<usize> {
    const START: [usize; 8] = [1, 5, 9, 17, 33, 65, 129, 193];
    const WIDTH: [usize; 8] = [2, 2, 3, 4, 5, 6, 6, 6];
    Ok(START[slot] + bits.read(WIDTH[slot])?)
}
