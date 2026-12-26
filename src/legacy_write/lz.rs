//! Bloques LZ del formato clásico (versión de extracción 2.9).
//! Los árboles y el empaquetado de sus longitudes se comparten con RAR 5.

use crate::encoder::{BLOCK, Bits, Stream, chains, huffman, split, tables};

const DIST: usize = 299;
const LOW: usize = DIST + 60;
const LENGTH: usize = LOW + 17;
const TOTAL: usize = LENGTH + 28;
const MAX_LEN: usize = 257; // Representable tanto en un salto nuevo como en uno repetido.

#[derive(Default)]
struct History {
    offsets: [usize; 4],
    length: usize,
}

impl History {
    fn record(&mut self, tokens: &mut Stream<TOTAL>, len: usize, distance: usize) {
        if self.offsets[0] == distance && self.length == len {
            tokens.symbol(258);
            return;
        }
        self.length = len;
        if let Some(index) = self.offsets.iter().position(|&d| d == distance) {
            self.offsets[..=index].rotate_right(1);
            tokens.symbol(259 + index);
            let (slot, residual, width) = split(len - 2, 2);
            tokens.symbol(LENGTH + slot);
            tokens.raw(residual, width);
            return;
        }

        self.offsets.rotate_right(1);
        self.offsets[0] = distance;
        // En una ventana de 256 KiB solo interviene el primer umbral.
        let (slot, residual, width) = split(len - 3 - usize::from(distance >= 8192), 2);
        tokens.symbol(271 + slot);
        tokens.raw(residual, width);

        let (slot, residual, width) = split(distance - 1, 1);
        tokens.symbol(DIST + slot);
        if slot < 10 {
            tokens.raw(residual, width);
        } else {
            tokens.raw(residual >> 4, width - 4);
            tokens.symbol(LOW + (residual & 15));
        }
    }
}

/// Prueba primero las coincidencias más cercanas. Una posición se visita
/// como máximo 24 veces, incluso si los hashes del bloque coinciden.
fn longest(data: &[u8], links: &[u32], pos: usize) -> Option<(usize, usize)> {
    let limit = (data.len() - pos).min(MAX_LEN);
    let mut candidate = *links.get(pos)?;
    let mut best = 2;
    let mut distance = 0;
    for _ in 0..24 {
        if candidate == u32::MAX {
            break;
        }
        let at = candidate as usize;
        candidate = links[at];
        if data[at + best] != data[pos + best] {
            continue;
        }
        let mut n = 0;
        while n < limit && data[at + n] == data[pos + n] {
            n += 1;
        }
        if n > best && (n >= 4 || pos - at < 8192) {
            best = n;
            distance = pos - at;
            if n == limit || n >= 128 {
                break;
            }
        }
    }
    (distance != 0).then_some((best, distance))
}

pub(super) fn encode(data: &[u8], last: bool) -> Vec<u8> {
    debug_assert!(!data.is_empty() && data.len() <= BLOCK && BLOCK <= 256 * 1024);
    let links = chains(data);
    let mut history = History::default();
    let mut tokens = Stream::<TOTAL>::new(data.len().min(8192));
    let mut pos = 0;
    while pos < data.len() {
        if let Some((len, distance)) = longest(data, &links, pos)
            && (len >= 24 || longest(data, &links, pos + 1).is_none_or(|(n, _)| n <= len + 1))
        {
            history.record(&mut tokens, len, distance);
            pos += len;
        } else {
            tokens.symbol(usize::from(data[pos]));
            pos += 1;
        }
    }
    tokens.symbol(256);
    // 1 cambia las tablas dentro del mismo fichero. 01 finaliza el fichero.
    tokens.raw(1, if last { 2 } else { 1 });

    let mut codes = Vec::with_capacity(TOTAL);
    for range in [0..DIST, DIST..LOW, LOW..LENGTH, LENGTH..TOTAL] {
        codes.extend(huffman(&tokens.histogram[range]));
    }
    let mut bits = Bits::default();
    bits.put(0, 2); // Modo LZ, sin heredar longitudes del bloque anterior.
    tables(&mut bits, &codes);
    tokens.write(&mut bits, &codes);
    if bits.used != 0 {
        bits.put(0, 8 - bits.used);
    }
    bits.bytes
}
