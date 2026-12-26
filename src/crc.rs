//! CRC-32/ISO-HDLC, usado en las cabeceras y los datos sin comprimir.
const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut n = 0;
    while n < 256 {
        let mut v = n as u32;
        let mut i = 0;
        while i < 8 {
            v = if v & 1 != 0 {
                (v >> 1) ^ 0xedb88320
            } else {
                v >> 1
            };
            i += 1;
        }
        table[n] = v;
        n += 1;
    }
    table
};

// Procesar ocho bytes a la vez sin depender de instrucciones de una CPU concreta.
const SLICES: [[u32; 256]; 8] = {
    let mut table = [TABLE; 8];
    let mut i = 1;
    while i < 8 {
        let mut n = 0;
        while n < 256 {
            let v = table[i - 1][n];
            table[i][n] = (v >> 8) ^ TABLE[(v & 255) as usize];
            n += 1;
        }
        i += 1;
    }
    table
};

#[derive(Default)]
pub(crate) struct Crc(pub(crate) u32);

impl Crc {
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        let mut v = !self.0;
        let (chunks, rest) = bytes.as_chunks::<8>();
        let tables = &SLICES;
        for b in chunks {
            let a = (v ^ u32::from_le_bytes([b[0], b[1], b[2], b[3]])).to_le_bytes();
            v = tables[7][a[0] as usize]
                ^ tables[6][a[1] as usize]
                ^ tables[5][a[2] as usize]
                ^ tables[4][a[3] as usize]
                ^ tables[3][b[4] as usize]
                ^ tables[2][b[5] as usize]
                ^ tables[1][b[6] as usize]
                ^ tables[0][b[7] as usize];
        }
        for &byte in rest {
            v = (v >> 8) ^ TABLE[usize::from(v as u8 ^ byte)];
        }
        self.0 = !v;
    }

    pub(crate) fn of(bytes: &[u8]) -> u32 {
        let mut crc = Self::default();
        crc.update(bytes);
        crc.0
    }
}

#[test]
fn check_vector() {
    let mut crc = Crc::default();
    crc.update(b"123");
    crc.update(b"456789");
    assert_eq!(crc.0, 0xcbf43926);
    assert_eq!(Crc::of(b"123456789"), crc.0);
}
