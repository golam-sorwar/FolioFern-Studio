//! Products of whole-number matrices, which is where nearly all the time goes.

/// One sum of products. Written as plain loops, because closures would not get the wide instructions of the caller.
#[inline(always)]
fn one(a: &[i16], b: &[i8]) -> i32 {
    let mut sum = 0i32;
    for (x, y) in a.iter().zip(b) {
        // The largest network stays far below the limit of 32 bits; checking each step would forbid wide registers.
        sum = sum.wrapping_add((*x as i32).wrapping_mul(*y as i32));
    }
    sum
}

/// `a` holds rows of `n` values, `weights` one row of `n` values for every output.
#[inline(always)]
fn all(a: &[i16], n: usize, weights: &[i8], scale: f32, out: &mut [f32]) {
    let outs = weights.len() / n;
    let (whole, rest) = weights.split_at(outs / 4 * 4 * n);
    // A few rows of weights stay close to the processor while every input passes over them.
    for (k, w) in whole.chunks_exact(4 * n).enumerate() {
        let w = [&w[..n], &w[n..2 * n], &w[2 * n..3 * n], &w[3 * n..]];
        for (row, o) in a.chunks_exact(n).zip(out.chunks_exact_mut(outs)) {
            for (o, w) in o[4 * k..4 * k + 4].iter_mut().zip(w) {
                *o = one(row, w) as f32 * scale;
            }
        }
    }
    for (k, w) in rest.chunks_exact(n).enumerate() {
        for (row, o) in a.chunks_exact(n).zip(out.chunks_exact_mut(outs)) {
            o[outs / 4 * 4 + k] = one(row, w) as f32 * scale;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
fn widest(a: &[i16], n: usize, weights: &[i8], scale: f32, out: &mut [f32]) {
    all(a, n, weights, scale, out)
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn wide(a: &[i16], n: usize, weights: &[i8], scale: f32, out: &mut [f32]) {
    all(a, n, weights, scale, out)
}

/// The same result on every processor, computed with the widest instructions this one has.
pub fn multiply(a: &[i16], n: usize, weights: &[i8], scale: f32, out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx512bw") && std::is_x86_feature_detected!("avx512vl") {
            // SAFETY: the processor has the instructions; the function itself is ordinary safe code.
            return unsafe { widest(a, n, weights, scale, out) };
        }
        if std::is_x86_feature_detected!("avx2") {
            // SAFETY: as above.
            return unsafe { wide(a, n, weights, scale, out) };
        }
    }
    all(a, n, weights, scale, out)
}

/// Sum of products, in lanes so that the compiler can use wide registers.
#[inline]
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let ((x, end), (y, last)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let rest: f32 = end.iter().zip(last).map(|(a, b)| a * b).sum();
    let mut l = [0f32; 8];
    for (x, y) in x.iter().zip(y) {
        for i in 0..8 {
            l[i] += x[i] * y[i];
        }
    }
    l.iter().sum::<f32>() + rest
}
#[inline]
pub fn add_scaled(to: &mut [f32], from: &[f32], by: f32) {
    to.iter_mut().zip(from).for_each(|(t, f)| *t += f * by);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_instruction_set_gives_the_same_numbers() {
        let mut r = 7u32;
        let mut next = || {
            r = r.wrapping_mul(1_103_515_245).wrapping_add(12345);
            ((r >> 16) % 255) as i32 - 127
        };
        for (n, outs, rows) in [(384, 7, 3), (33, 9, 1), (256, 4, 2)] {
            let a: Vec<i16> = (0..n * rows).map(|_| next() as i16).collect();
            let w: Vec<i8> = (0..n * outs).map(|_| next() as i8).collect();
            let (mut x, mut y) = (vec![0.0; rows * outs], vec![0.0; rows * outs]);
            multiply(&a, n, &w, 0.5, &mut x);
            all(&a, n, &w, 0.5, &mut y);
            assert_eq!(x, y);
            let one: i32 = (0..n).map(|i| a[i] as i32 * w[n + i] as i32).sum();
            assert_eq!(x[1], one as f32 * 0.5);
        }
    }
}
