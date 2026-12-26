//! Codificador LZ con tablas Huffman independientes por bloque.
//! Los símbolos se numeran aquí en el orden en que se serializan las tablas.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub(crate) const BLOCK: usize = 256 * 1024;
const DIST: usize = 306;
const ALIGN: usize = DIST + 64;
const REPEAT: usize = ALIGN + 16;
const TOTAL: usize = REPEAT + 44;

#[derive(Clone, Copy, Default)]
pub(crate) struct Code {
    pub(crate) value: u16,
    pub(crate) width: u8,
}

/// Construye un árbol completo, incluso para alfabetos con menos de dos
/// símbolos usados. Si hay ramas demasiado profundas, suaviza los pesos
/// y reconstruye. En el límite todos los pesos son 1.
pub(crate) fn huffman(weights: &[u32]) -> Vec<Code> {
    let n = weights.len();
    let mut weights = weights.to_vec();
    let required = 2_usize.saturating_sub(weights.iter().filter(|&&w| w > 0).count());
    for w in weights.iter_mut().filter(|w| **w == 0).take(required) {
        *w = 1;
    }

    let lengths = loop {
        let mut heap = BinaryHeap::new();
        for (i, &w) in weights.iter().enumerate() {
            if w != 0 {
                heap.push(Reverse((w, i)));
            }
        }
        let mut edges = Vec::with_capacity(n);
        while heap.len() > 1 {
            let Reverse((wa, a)) = heap.pop().unwrap();
            let Reverse((wb, b)) = heap.pop().unwrap();
            heap.push(Reverse((wa + wb, n + edges.len())));
            edges.push((a, b));
        }
        let mut depth = vec![0_u8; n + edges.len()];
        for (i, &(left, right)) in edges.iter().enumerate().rev() {
            let next = depth[n + i] + 1;
            depth[left] = next;
            depth[right] = next;
        }
        depth.truncate(n);
        if depth.iter().all(|&d| d <= 15) {
            break depth;
        }
        for w in &mut weights {
            *w = w.div_ceil(2);
        }
    };
    let mut codes = vec![Code::default(); n];
    let mut next = 0;
    for width in 1..=15 {
        next <<= 1;
        for (i, &len) in lengths.iter().enumerate() {
            if len == width {
                codes[i] = Code { value: next, width };
                next += 1;
            }
        }
    }
    debug_assert_eq!(next, 1 << 15);
    codes
}

#[derive(Default)]
pub(crate) struct Bits {
    pub(crate) bytes: Vec<u8>,
    pub(crate) pending: u32,
    pub(crate) used: u8,
}

impl Bits {
    pub(crate) fn put(&mut self, value: u16, width: u8) {
        debug_assert!(width <= 16 && u32::from(value) < 1 << width);
        self.pending = (self.pending << width) | u32::from(value);
        self.used += width;
        while self.used >= 8 {
            self.used -= 8;
            self.bytes.push((self.pending >> self.used) as u8);
        }
    }

    fn finish(mut self, last: bool) -> Vec<u8> {
        let end = self.used.wrapping_sub(1) & 7;
        if self.used != 0 {
            self.put(0, 8 - self.used);
        }
        let n = self.bytes.len();
        let extra = u8::from(n > 255) + u8::from(n > 65535);
        let flags = 0x80 | (u8::from(last) << 6) | (extra << 3) | end;
        let size = n.to_le_bytes();
        let size = &size[..=usize::from(extra)];
        let checksum = size.iter().fold(0x5a ^ flags, |a, b| a ^ b);
        let mut result = Vec::with_capacity(n + 5);
        result.extend([flags, checksum]);
        result.extend_from_slice(size);
        result.extend_from_slice(&self.bytes);
        result
    }
}

enum Event {
    Symbol(u16),
    Raw(u16, u8),
}

pub(crate) struct Stream<const N: usize> {
    pub(crate) histogram: [u32; N],
    events: Vec<Event>,
}

impl<const N: usize> Stream<N> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            histogram: [0; N],
            events: Vec::with_capacity(capacity),
        }
    }

    pub(crate) fn symbol(&mut self, index: usize) {
        self.histogram[index] += 1;
        self.events.push(Event::Symbol(index as u16));
    }

    pub(crate) fn raw(&mut self, value: usize, width: u8) {
        if width != 0 {
            self.events.push(Event::Raw(value as u16, width));
        }
    }

    pub(crate) fn write(self, bits: &mut Bits, codes: &[Code]) {
        for event in self.events {
            match event {
                Event::Symbol(i) => {
                    let Code { value, width } = codes[usize::from(i)];
                    bits.put(value, width);
                }
                Event::Raw(value, width) => bits.put(value, width),
            }
        }
    }
}

pub(crate) fn tables(bits: &mut Bits, codes: &[Code]) {
    let mut runs = Stream::<20>::new(TOTAL);
    let mut offset = 0;
    while offset < codes.len() {
        let width = codes[offset].width;
        let mut count = codes[offset..]
            .iter()
            .take_while(|c| c.width == width)
            .count();
        offset += count;
        if width != 0 {
            runs.symbol(width.into());
            count -= 1;
        }
        let repeat = if width == 0 { 18 } else { 16 };
        while count >= 3 {
            let n = count.min(138);
            if n >= 11 {
                runs.symbol(repeat + 1);
                runs.raw(n - 11, 7);
            } else {
                runs.symbol(repeat);
                runs.raw(n - 3, 3);
            }
            count -= n;
        }
        for _ in 0..count {
            runs.symbol(width.into());
        }
    }
    let levels = huffman(&runs.histogram);
    for code in &levels {
        bits.put(code.width.into(), 4);
        if code.width == 15 {
            bits.put(0, 4);
        }
    }
    runs.write(bits, &levels);
}

/// Divide un entero en el símbolo Huffman de rango y el residuo binario.
/// Hay cuatro rangos por potencia de dos para longitudes y dos para distancias.
pub(crate) fn split(value: usize, order: u32) -> (usize, usize, u8) {
    let width = value.max(1).ilog2().saturating_sub(order);
    let slot = (value >> width) + ((width as usize) << order);
    (slot, value & ((1 << width) - 1), width as u8)
}

#[derive(Default)]
struct Recent {
    distances: [usize; 4],
    length: usize,
}

impl Recent {
    fn emit(&mut self, stream: &mut Stream<TOTAL>, length: usize, distance: usize) {
        if self.distances[0] == distance && self.length == length {
            stream.symbol(257);
            return;
        }
        self.length = length;
        if let Some(k) = self.distances.iter().position(|&d| d == distance) {
            self.distances[..=k].rotate_right(1);
            let (slot, value, width) = split(length - 2, 2);
            stream.symbol(258 + k);
            stream.symbol(REPEAT + slot);
            stream.raw(value, width);
            return;
        }
        self.distances.rotate_right(1);
        self.distances[0] = distance;
        let bonus = usize::from(distance > 256) + usize::from(distance > 8192);
        let (slot, value, width) = split(length - 2 - bonus, 2);
        stream.symbol(262 + slot);
        stream.raw(value, width);
        let (slot, value, width) = split(distance - 1, 1);
        stream.symbol(DIST + slot);
        if width < 4 {
            stream.raw(value, width);
        } else {
            stream.raw(value >> 4, width - 4);
            stream.symbol(ALIGN + (value & 15));
        }
    }
}

const NONE: u32 = u32::MAX;
const MAX_MATCH: usize = 4097;

/// Cada posición enlaza con la anterior que comparte el hash de tres bytes.
/// Las cadenas se limitan para no disparar el coste en entradas adversas.
pub(crate) fn chains(src: &[u8]) -> Vec<u32> {
    let mut heads = vec![NONE; (src.len() * 2).next_power_of_two().min(65536)];
    let mask = heads.len() - 1;
    let mut links = Vec::with_capacity(src.len());
    for window in src.windows(3) {
        let key = u32::from_le_bytes([window[0], window[1], window[2], 0]);
        let hash = (key.wrapping_mul(0x9e37_79b1) >> 16) as usize & mask;
        links.push(std::mem::replace(&mut heads[hash], links.len() as u32));
    }
    links
}

fn find(src: &[u8], links: &[u32], pos: usize, recent: &Recent) -> (usize, usize) {
    let max = (src.len() - pos).min(MAX_MATCH);
    let mut best = (0, 0);
    let mut score = 0;
    let mut link = links.get(pos).copied().unwrap_or(NONE);
    for _ in 0..32 {
        if link == NONE {
            break;
        }
        let prev = link as usize;
        link = links[prev];
        let distance = pos - prev;
        let cached = recent.distances.contains(&distance);
        let cost = if cached {
            3
        } else {
            6 + distance.ilog2() as usize
        };
        let min = ((score + cost) / 8 + 1).max(3 + usize::from(distance > 8192 && !cached));
        if min > max || src[prev + min - 1] != src[pos + min - 1] {
            continue;
        }
        let mut length = 0;
        while length < max && src[prev + length] == src[pos + length] {
            length += 1;
        }
        if length >= min {
            best = (length, distance);
            score = length * 8 - cost;
            if length == max || length >= 128 {
                break;
            }
        }
    }
    best
}

pub(crate) fn encode(src: &[u8], last: bool, extended: bool) -> Vec<u8> {
    debug_assert!(!src.is_empty() && src.len() <= BLOCK);
    let links = chains(src);
    let mut tokens = Stream::<TOTAL>::new(src.len().min(8192));
    let mut recent = Recent::default();
    let mut pos = 0;
    while pos < src.len() {
        let (len, distance) = find(src, &links, pos, &recent);
        // Aplazar una coincidencia corta si el siguiente byte abre otra mejor.
        if len == 0 || (len < 24 && find(src, &links, pos + 1, &recent).0 > len + 1) {
            tokens.symbol(usize::from(src[pos]));
            pos += 1;
        } else {
            recent.emit(&mut tokens, len, distance);
            pos += len;
        }
    }
    let mut codes = Vec::with_capacity(TOTAL);
    for range in [0..DIST, DIST..ALIGN, ALIGN..REPEAT, REPEAT..TOTAL] {
        codes.extend(huffman(&tokens.histogram[range]));
    }
    let mut bits = Bits::default();
    if extended {
        // RAR 7 define 80 símbolos de distancia. Los 16 de mayor alcance
        // quedan sin usar con nuestra ventana de 256 KiB.
        let mut expanded = Vec::with_capacity(TOTAL + 16);
        expanded.extend_from_slice(&codes[..ALIGN]);
        expanded.extend([Code::default(); 16]);
        expanded.extend_from_slice(&codes[ALIGN..]);
        tables(&mut bits, &expanded);
    } else {
        tables(&mut bits, &codes);
    }
    tokens.write(&mut bits, &codes);
    bits.finish(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots() {
        assert_eq!(split(7, 2), (7, 0, 0));
        assert_eq!(split(8, 2), (8, 0, 1));
        assert_eq!(split(4095, 2), (43, 511, 9));
        assert_eq!(split(255, 1), (15, 63, 6));
        assert_eq!(split(BLOCK - 1, 1), (35, 65535, 16));
    }

    #[test]
    fn bounded_huffman() {
        let mut histogram = vec![1; 24];
        for i in 2..histogram.len() {
            histogram[i] = histogram[i - 1] + histogram[i - 2];
        }
        let tree = huffman(&histogram);
        assert!(tree.iter().all(|c| (1..=15).contains(&c.width)));
        assert_eq!(
            tree.iter().map(|c| 1_u32 << (15 - c.width)).sum::<u32>(),
            32768
        );
    }
}
