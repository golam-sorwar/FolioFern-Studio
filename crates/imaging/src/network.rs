//! The arithmetic of a small network that is nothing but layers of 3 by 3 filters. A general engine needs several
//! times as long for it, and enlarging a photograph takes minutes as it is.

const LANES: usize = 16;

pub struct Layer {
    from: usize,
    to: usize,
    /// For every sixteen results: nine places times `from` values, each with sixteen weights side by side.
    weights: Vec<f32>,
    bias: Vec<f32>,
    /// What negative results are multiplied by. The last layer has none.
    slope: Option<Vec<f32>>,
}
impl Layer {
    /// `weights` holds nine numbers for every value that goes in, for every value that comes out.
    pub fn new(from: usize, weights: &[f32], bias: &[f32], slope: Option<&[f32]>) -> Option<Self> {
        let to = bias.len();
        let fits = from > 0 && to > 0 && to.is_multiple_of(LANES) && weights.len() == to * from * 9;
        if !fits || slope.is_some_and(|s| s.len() != to) {
            return None;
        }
        let mut w = vec![0.0; weights.len()];
        for (i, v) in weights.iter().enumerate() {
            let (t, f, k) = (i / (from * 9), i / 9 % from, i % 9);
            w[(t / LANES * 9 * from + k * from + f) * LANES + t % LANES] = *v;
        }
        Some(Self {
            from,
            to,
            weights: w,
            bias: bias.to_vec(),
            slope: slope.map(<[f32]>::to_vec),
        })
    }
}

/// Runs the layers on a picture of `w` by `h`, given and returned pixel by pixel. Zeros surround it.
pub fn run(layers: &[Layer], w: usize, h: usize, picture: &[f32]) -> Option<Vec<f32>> {
    if w == 0 || h == 0 || picture.len() != layers.first()?.from * w * h {
        return None;
    }
    // One pixel of zeros on every side, so that the inner loop has no special cases. The two lists are used again
    // for every layer, because fresh memory costs more time than some of the arithmetic.
    let wide = w + 2;
    let (mut a, mut around) = (picture.to_vec(), vec![]);
    for l in layers {
        if a.len() != w * h * l.from {
            return None;
        }
        around.clear();
        around.resize(wide * (h + 2) * l.from, 0.0);
        for (y, row) in a.chunks_exact(w * l.from).enumerate() {
            let at = ((y + 1) * wide + 1) * l.from;
            around[at..at + row.len()].copy_from_slice(row);
        }
        a.resize(w * h * l.to, 0.0);
        for (y, row) in a.chunks_exact_mut(w * l.to).enumerate() {
            line(l, wide, &around[y * wide * l.from..(y + 3) * wide * l.from], row);
        }
    }
    Some(a)
}

/// Adds the bias, applies the slope and stores sixteen results for one pixel.
#[inline(always)]
fn finish(l: &Layer, first: usize, sum: &[f32; LANES], o: &mut [f32]) {
    for j in 0..LANES {
        let v = sum[j] + l.bias[first + j];
        o[first + j] = match &l.slope {
            Some(s) if v < 0.0 => v * s[first + j],
            _ => v,
        };
    }
}

/// Makes the function for one kind of processor: `$n` pixels at a time, each in `$r` registers of `$k` numbers.
/// Left to itself, the compiler does not keep the sums in registers, and that costs a factor of ten.
#[cfg(target_arch = "x86_64")]
macro_rules! kernel {
    ($name:ident, $features:literal, $n:literal, $r:literal, $k:literal, $zero:ident, $one:ident, $load:ident, $store:ident, $add:ident) => {
        #[target_feature(enable = $features)]
        fn $name(l: &Layer, wide: usize, rows: &[f32], out: &mut [f32]) {
            use std::arch::x86_64::*;
            let w = wide - 2;
            if w < $n {
                return plain(l, wide, rows, out);
            }
            let mut x = 0;
            while x < w {
                // The last pixels are done together with some before them that are finished already.
                x = x.min(w - $n);
                for (p, panel) in l.weights.chunks_exact(9 * l.from * LANES).enumerate() {
                    let mut sum = [[$zero(); $r]; $n];
                    for (k, part) in panel.chunks_exact(l.from * LANES).enumerate() {
                        let at = (k / 3 * wide + x + k % 3) * l.from;
                        let source = &rows[at..at + $n * l.from];
                        for (c, weights) in part.as_chunks::<LANES>().0.iter().enumerate() {
                            // SAFETY: `weights` holds sixteen numbers, which are `$r` times `$k`.
                            let g: [_; $r] = std::array::from_fn(|r| unsafe { $load(weights.as_ptr().add(r * $k)) });
                            for i in 0..$n {
                                // SAFETY: `i` is below `$n` and `c` below `l.from`, so this is inside `source`.
                                let v = $one(unsafe { *source.get_unchecked(i * l.from + c) });
                                for r in 0..$r {
                                    sum[i][r] = $add(v, g[r], sum[i][r]);
                                }
                            }
                        }
                    }
                    for (i, sum) in sum.iter().enumerate() {
                        let mut s = [0f32; LANES];
                        for (part, v) in s.chunks_exact_mut($k).zip(sum) {
                            // SAFETY: every part holds `$k` numbers.
                            unsafe { $store(part.as_mut_ptr(), *v) };
                        }
                        finish(l, p * LANES, &s, &mut out[(x + i) * l.to..][..l.to]);
                    }
                }
                x += $n;
            }
        }
    };
}
#[cfg(target_arch = "x86_64")]
kernel!(
    widest,
    "avx512f",
    12,
    1,
    16,
    _mm512_setzero_ps,
    _mm512_set1_ps,
    _mm512_loadu_ps,
    _mm512_storeu_ps,
    _mm512_fmadd_ps
);
#[cfg(target_arch = "x86_64")]
kernel!(
    wider,
    "avx2,fma",
    6,
    2,
    8,
    _mm256_setzero_ps,
    _mm256_set1_ps,
    _mm256_loadu_ps,
    _mm256_storeu_ps,
    _mm256_fmadd_ps
);

/// For every other processor.
fn plain(l: &Layer, wide: usize, rows: &[f32], out: &mut [f32]) {
    for (x, o) in out.chunks_exact_mut(l.to).enumerate() {
        for (p, panel) in l.weights.chunks_exact(9 * l.from * LANES).enumerate() {
            let mut sum = [0f32; LANES];
            for (k, part) in panel.chunks_exact(l.from * LANES).enumerate() {
                let at = (k / 3 * wide + x + k % 3) * l.from;
                for (v, weights) in rows[at..at + l.from].iter().zip(part.as_chunks::<LANES>().0.iter()) {
                    for (s, g) in sum.iter_mut().zip(weights) {
                        *s += v * g;
                    }
                }
            }
            finish(l, p * LANES, &sum, o);
        }
    }
}
fn line(l: &Layer, wide: usize, rows: &[f32], out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx512f") {
            // SAFETY: the processor has the instructions; what the function does inside is explained there.
            return unsafe { widest(l, wide, rows, out) };
        }
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") {
            // SAFETY: as above.
            return unsafe { wider(l, wide, rows, out) };
        }
    }
    plain(l, wide, rows, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_give_what_their_definition_says() {
        let (w, h, from, to) = (15, 4, 3, 32);
        let some = |n: usize| {
            (0..n)
                .map(|i| ((i * 7919) % 101) as f32 / 50.0 - 1.0)
                .collect::<Vec<f32>>()
        };
        let (weights, bias, slope, img) = (some(to * from * 9), some(to), some(to), some(w * h * from));
        let layer = Layer::new(from, &weights, &bias, Some(&slope)).unwrap();
        let mut wanted = vec![];
        for (y, x, t) in (0..h).flat_map(|y| (0..w).flat_map(move |x| (0..to).map(move |t| (y, x, t)))) {
            let mut sum = bias[t];
            for (k, f) in (0..9).flat_map(|k| (0..from).map(move |f| (k, f))) {
                let (py, px) = (y + k / 3, x + k % 3);
                if (1..=h).contains(&py) && (1..=w).contains(&px) {
                    sum += img[((py - 1) * w + px - 1) * from + f] * weights[(t * from + f) * 9 + k];
                }
            }
            wanted.push(if sum < 0.0 { sum * slope[t] } else { sum });
        }
        let close = |v: &[f32]| wanted.iter().zip(v).all(|(a, b)| (a - b).abs() < 1e-4);
        assert!(close(&run(std::slice::from_ref(&layer), w, h, &img).unwrap()));
        // Every way that this processor understands, not only the fastest.
        let mut around = vec![0.0; (w + 2) * (h + 2) * from];
        for (i, v) in img.iter().enumerate() {
            let (y, r) = (i / (w * from), i % (w * from));
            around[((y + 1) * (w + 2) + 1) * from + r] = *v;
        }
        let each = |f: &dyn Fn(&[f32], &mut [f32])| {
            let mut out = vec![0.0; wanted.len()];
            for (y, row) in out.chunks_exact_mut(w * to).enumerate() {
                f(&around[y * (w + 2) * from..(y + 3) * (w + 2) * from], row);
            }
            close(&out)
        };
        assert!(each(&|rows, out| plain(&layer, w + 2, rows, out)));
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") {
            // SAFETY: the processor has the instructions.
            assert!(each(&|rows, out| unsafe { wider(&layer, w + 2, rows, out) }));
        }
        assert!(run(&[layer], w, h, &img[1..]).is_none());
        assert!(Layer::new(3, &weights[1..], &bias, None).is_none());
    }
}
