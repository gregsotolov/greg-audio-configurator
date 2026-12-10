// Procedurally drawn app icon and chime sound.
//
// This file has no dependencies so that build.rs can `include!` it to produce the
// .ico embedded in the exe, while the app uses the same code to draw tray icons
// (with a coloured badge for the active preset) at runtime.

#[allow(dead_code)]
pub const ICON_TOP: [u8; 3] = [0x2f, 0x6f, 0xdf];
#[allow(dead_code)]
pub const ICON_BOTTOM: [u8; 3] = [0x1a, 0x4b, 0xb3];

/// Renders the app icon as straight (non-premultiplied) RGBA, `size` x `size` pixels.
/// `badge` adds a filled circle in the bottom-right corner in that colour.
#[allow(dead_code)]
pub fn render_icon(size: u32, badge: Option<[u8; 3]>) -> Vec<u8> {
    const SS: u32 = 4; // supersampling per axis
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0f32; 4]; // premultiplied rgba accumulator
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / s;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / s;
                    let c = sample(x, y, badge);
                    let a = c[3];
                    acc[0] += c[0] * a;
                    acc[1] += c[1] * a;
                    acc[2] += c[2] * a;
                    acc[3] += a;
                }
            }
            let n = (SS * SS) as f32;
            let a = acc[3] / n;
            let i = ((py * size + px) * 4) as usize;
            if a > 0.0 {
                out[i] = (acc[0] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[i + 1] = (acc[1] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[i + 2] = (acc[2] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[i + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Colour (r, g, b, a in 0..1) of the icon at normalised coordinates.
fn sample(x: f32, y: f32, badge: Option<[u8; 3]>) -> [f32; 4] {
    let (bcx, bcy, br, gap) = (0.76, 0.76, 0.235, 0.075);
    if let Some(col) = badge {
        let d = ((x - bcx).powi(2) + (y - bcy).powi(2)).sqrt();
        if d <= br {
            return [col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0, 1.0];
        }
        if d <= br + gap {
            return [0.0; 4];
        }
    }
    if !in_round_rect(x, y, 0.03, 0.03, 0.97, 0.97, 0.22) {
        return [0.0; 4];
    }
    if in_glyph(x, y) {
        return [1.0, 1.0, 1.0, 1.0];
    }
    let t = y.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| (a as f32 * (1.0 - t) + b as f32 * t) / 255.0;
    [mix(ICON_TOP[0], ICON_BOTTOM[0]), mix(ICON_TOP[1], ICON_BOTTOM[1]), mix(ICON_TOP[2], ICON_BOTTOM[2]), 1.0]
}

fn in_round_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// Speaker with two sound waves.
fn in_glyph(x: f32, y: f32) -> bool {
    // speaker body
    if (0.20..=0.33).contains(&x) && (0.395..=0.605).contains(&y) {
        return true;
    }
    // cone: trapezoid widening to the right
    if (0.33..=0.50).contains(&x) {
        let t = (x - 0.33) / 0.17;
        let half = 0.105 + t * (0.25 - 0.105);
        if (y - 0.5).abs() <= half {
            return true;
        }
    }
    // waves: arcs centred on the cone mouth
    let (cx, cy) = (0.47, 0.5);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    let ang = (y - cy).atan2(x - cx).abs();
    if x > cx && ang < 0.85 {
        let w = 0.035;
        if (d - 0.17).abs() <= w || (d - 0.30).abs() <= w {
            return true;
        }
    }
    false
}

/// Builds a .ico file (32-bit BMP entries) holding the icon at the given sizes.
#[allow(dead_code)]
pub fn build_ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp_entry(s, &render_icon(s, None))).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let dim = if *s >= 256 { 0 } else { *s as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0); // palette
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend_from_slice(&img);
    }
    out
}

fn bmp_entry(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mask_row = size.div_ceil(32) * 4;
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(size * size * 4 + mask_row * size).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    out.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
    out
}

/// Encodes RGBA pixels as a PNG using uncompressed deflate blocks (no dependencies).
#[allow(dead_code)]
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A short, soft two-note chime as a 16-bit mono PCM WAV file.
#[allow(dead_code)]
pub fn chime_wav() -> Vec<u8> {
    let rate = 44_100u32;
    let notes = [(1046.5f32, 0.0f32), (1568.0, 0.085)];
    let total = 0.42f32;
    let n = (rate as f32 * total) as usize;
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let mut v = 0.0f32;
        for (freq, start) in notes {
            if t >= start {
                let lt = t - start;
                let attack = (lt / 0.006).min(1.0);
                let env = attack * (-lt * 11.0).exp();
                let tone =
                    (std::f32::consts::TAU * freq * lt).sin() + 0.18 * (std::f32::consts::TAU * freq * 2.0 * lt).sin();
                v += tone * env * 0.22;
            }
        }
        let fade = ((total - t) / 0.03).clamp(0.0, 1.0);
        samples.push((v * fade * i16::MAX as f32).clamp(i16::MIN as f32, i16::MAX as f32) as i16);
    }
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
