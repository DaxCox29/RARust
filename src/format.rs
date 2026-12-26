use crate::{crc::Crc, invalid};
use std::io::{self, Read, Write};

pub(crate) const MAGIC: &[u8; 8] = b"Rar!\x1a\x07\x01\0";

pub(crate) fn put(dst: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        dst.push(n as u8 | 128);
        n >>= 7;
    }
    dst.push(n as u8);
}

pub(crate) fn vint<R: Read>(src: &mut R) -> io::Result<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let mut byte = [0];
        src.read_exact(&mut byte)?;
        let b = byte[0];
        if shift == 63 && b > 1 {
            return Err(invalid("Entero RAR fuera de rango"));
        }
        n |= u64::from(b & 127) << shift;
        if b < 128 {
            return Ok(n);
        }
    }
    Err(invalid("Entero RAR incompleto"))
}

pub(crate) fn u32le(src: &mut impl Read) -> io::Result<u32> {
    let mut b = [0; 4];
    src.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

pub(crate) fn write_header(dst: &mut impl Write, fields: &[u8]) -> io::Result<()> {
    let mut b = Vec::with_capacity(3 + fields.len());
    put(&mut b, fields.len() as u64);
    b.extend_from_slice(fields);
    dst.write_all(&Crc::of(&b).to_le_bytes())?;
    dst.write_all(&b)
}

pub(crate) fn read_header(src: &mut impl Read) -> io::Result<Vec<u8>> {
    let expected = u32le(src)?;
    let mut bytes = Vec::new();
    for _ in 0..3 {
        let mut b = [0];
        src.read_exact(&mut b)?;
        bytes.push(b[0]);
        if b[0] < 128 {
            let size = vint(&mut &bytes[..])? as usize;
            let pos = bytes.len();
            bytes.resize(pos + size, 0);
            src.read_exact(&mut bytes[pos..])?;
            if Crc::of(&bytes) != expected {
                return Err(invalid("CRC32 de cabecera incorrecto"));
            }
            bytes.drain(..pos);
            return Ok(bytes);
        }
    }
    Err(invalid("Cabecera RAR demasiado grande"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers() {
        for n in [0, 127, 128, 129, 16383, 16384, u64::MAX] {
            let mut b = vec![];
            put(&mut b, n);
            assert_eq!(vint(&mut &b[..]).unwrap(), n);
        }
        assert!(vint(&mut &[255; 10][..]).is_err());
        assert!(vint(&mut &[128][..]).is_err());
    }
}
