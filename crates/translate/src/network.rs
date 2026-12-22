//! The published translation networks: an encoder of self-attention layers and a decoder of simple recurrent
//! layers, with weights of eight bits. Reads the binary format those networks are published in.
use crate::{
    matrix::{add_scaled, dot, multiply},
    Error,
};
use std::{collections::HashMap, ops::Range};

const HEADS: usize = 8;
/// Far above any published network; protects memory from a damaged file.
const MOST_ITEMS: usize = 4096;

/// A product with a matrix of small whole numbers and, often, an addition.
struct Linear {
    /// One row of weights for every output.
    weights: Range<usize>,
    from: usize,
    to: usize,
    /// What inputs are multiplied by before they are rounded.
    fine: f32,
    scale: f32,
    add: Vec<f32>,
}
struct Norm {
    scale: Vec<f32>,
    add: Vec<f32>,
}
struct Attention {
    q: Linear,
    k: Linear,
    v: Linear,
    o: Linear,
    norm: Norm,
}
struct Forward {
    first: Linear,
    second: Linear,
    norm: Norm,
}
struct Recurrent {
    forget: Linear,
    input: Linear,
    norm: Norm,
}
struct Table {
    rows: Range<usize>,
    scale: f32,
}
pub struct Network {
    data: Vec<u8>,
    pub size: usize,
    words: usize,
    source: Table,
    target: Table,
    encoder: Vec<(Attention, Forward)>,
    decoder: Vec<(Recurrent, Attention, Forward)>,
    out: Linear,
}

struct Item {
    small: bool,
    shape: Vec<usize>,
    at: Range<usize>,
}
struct Items<'a> {
    data: &'a [u8],
    all: HashMap<String, Item>,
}
const BAD: Error = Error("this is not a translation model, or it is damaged");

impl Items<'_> {
    fn read(data: &[u8]) -> Result<Items<'_>, Error> {
        let mut at = 0usize;
        let word = |at: &mut usize| -> Result<usize, Error> {
            let b = data.get(*at..*at + 8).ok_or(BAD)?;
            *at += 8;
            usize::try_from(u64::from_le_bytes(b.try_into().map_err(|_| BAD)?)).map_err(|_| BAD)
        };
        let (version, count) = (word(&mut at)?, word(&mut at)?);
        if version != 1 || count > MOST_ITEMS {
            return Err(BAD);
        }
        let heads = (0..count)
            .map(|_| Ok([word(&mut at)?, word(&mut at)?, word(&mut at)?, word(&mut at)?]))
            .collect::<Result<Vec<_>, Error>>()?;
        let mut part = |n: usize| -> Result<Range<usize>, Error> {
            let end = at.checked_add(n).filter(|e| *e <= data.len()).ok_or(BAD)?;
            Ok(std::mem::replace(&mut at, end)..end)
        };
        let names = heads
            .iter()
            .map(|h| {
                let b = &data[part(h[0])?];
                Ok(String::from_utf8_lossy(b).trim_end_matches('\0').to_owned())
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let shapes = heads
            .iter()
            .map(|h| {
                if h[2] > 4 {
                    return Err(BAD);
                }
                let b = &data[part(h[2] * 4)?];
                let four = |c: &[u8]| i32::from_le_bytes([c[0], c[1], c[2], c[3]]).max(0) as usize;
                Ok(b.chunks_exact(4).map(four).collect::<Vec<_>>())
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let gap = &data[part(8)?];
        let gap = u64::from_le_bytes(gap.try_into().map_err(|_| BAD)?);
        part(usize::try_from(gap).map_err(|_| BAD)?)?;
        let mut all = HashMap::new();
        for ((h, name), shape) in heads.iter().zip(names).zip(shapes) {
            let at = part(h[3])?;
            all.insert(
                name,
                Item {
                    small: h[1] == 0x4101,
                    shape,
                    at,
                },
            );
        }
        Ok(Items { data, all })
    }
    fn item(&self, name: &str) -> Result<&Item, Error> {
        self.all.get(name).ok_or(BAD)
    }
    fn number(&self, at: usize) -> Result<f32, Error> {
        let b = self.data.get(at..at + 4).ok_or(BAD)?;
        let v = f32::from_le_bytes(b.try_into().map_err(|_| BAD)?);
        if v.is_finite() {
            Ok(v)
        } else {
            Err(BAD)
        }
    }
    fn floats(&self, name: &str, n: usize) -> Result<Vec<f32>, Error> {
        let i = self.item(name)?;
        if i.small || i.at.len() < n * 4 || i.shape.iter().product::<usize>() != n {
            return Err(BAD);
        }
        (0..n).map(|k| self.number(i.at.start + 4 * k)).collect()
    }
    /// Weights as small whole numbers, and what they were multiplied by.
    fn small(&self, name: &str, a: usize, b: usize) -> Result<Table, Error> {
        let i = self.item(name)?;
        let n = a.checked_mul(b).ok_or(BAD)?;
        if !i.small || i.shape != [a, b] || i.at.len() < n + 4 {
            return Err(BAD);
        }
        let scale = self.number(i.at.start + n)?;
        if scale <= 0.0 {
            return Err(BAD);
        }
        Ok(Table {
            rows: i.at.start..i.at.start + n,
            scale,
        })
    }
    /// Matrices other than word tables are stored with one row for every output.
    fn linear(&self, name: &str, add: Option<&str>, from: usize, to: usize) -> Result<Linear, Error> {
        let t = self.small(name, from, to)?;
        self.product(t, self.floats(&format!("{name}_QuantMultA"), 1)?[0], add, from, to)
    }
    fn product(&self, t: Table, fine: f32, add: Option<&str>, from: usize, to: usize) -> Result<Linear, Error> {
        if fine <= 0.0 {
            return Err(BAD);
        }
        Ok(Linear {
            weights: t.rows,
            from,
            to,
            fine,
            scale: 1.0 / (fine * t.scale),
            add: add.map(|a| self.floats(a, to)).transpose()?.unwrap_or_default(),
        })
    }
    fn norm(&self, name: &str, n: usize) -> Result<Norm, Error> {
        Ok(Norm {
            scale: self.floats(&format!("{name}_ln_scale"), n)?,
            add: self.floats(&format!("{name}_ln_bias"), n)?,
        })
    }
    fn attention(&self, p: &str, d: usize) -> Result<Attention, Error> {
        let part = |x: &str| self.linear(&format!("{p}_W{x}"), Some(&format!("{p}_b{x}")), d, d);
        Ok(Attention {
            q: part("q")?,
            k: part("k")?,
            v: part("v")?,
            o: part("o")?,
            norm: self.norm(&format!("{p}_Wo"), d)?,
        })
    }
    fn forward(&self, p: &str, d: usize) -> Result<Forward, Error> {
        let wide = *self.item(&format!("{p}_W1"))?.shape.get(1).ok_or(BAD)?;
        Ok(Forward {
            first: self.linear(&format!("{p}_W1"), Some(&format!("{p}_b1")), d, wide)?,
            second: self.linear(&format!("{p}_W2"), Some(&format!("{p}_b2")), wide, d)?,
            norm: self.norm(&format!("{p}_ffn"), d)?,
        })
    }
}

/// Text that has been read by the encoder: keys and values for every layer of the decoder.
struct Seen {
    keys: Vec<Vec<f32>>,
    values: Vec<Vec<f32>>,
}
/// One text that is being written.
struct Line {
    which: usize,
    last: Option<u32>,
    seen: Seen,
    states: Vec<Vec<f32>>,
    most: usize,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Written {
    pub ids: Vec<u32>,
    /// The network marked the end itself.
    pub ended: bool,
    /// From 0 to 1: how clearly the chosen pieces stood out from the next best, on average.
    pub clear: f32,
}

impl Network {
    pub fn read(data: Vec<u8>) -> Result<Self, Error> {
        let i = Items::read(&data)?;
        let settings = i.item("special:model.yml")?;
        let settings = String::from_utf8_lossy(&data[settings.at.clone()]).into_owned();
        let is = |k: &str, v: &str| {
            settings
                .lines()
                .any(|l| l.trim_end_matches('\0') == format!("{k}: {v}"))
        };
        // Other shapes exist; running one as if it were this one would give nonsense.
        if !(is("type", "transformer")
            && is("transformer-decoder-autoreg", "rnn")
            && is("dec-cell", "ssru")
            && is("transformer-heads", "8")
            && is("transformer-ffn-activation", "relu")
            && is("transformer-postprocess", "dan")
            && is("transformer-preprocess", "\"\"")
            && is("transformer-postprocess-top", "\"\"")
            && is("transformer-train-position-embeddings", "false")
            && is("transformer-tied-layers", "[]"))
        {
            return Err(Error("this kind of translation model is not supported"));
        }
        let own = i.all.contains_key("decoder_Wemb");
        let (source, target) = if own {
            ("encoder_Wemb", "decoder_Wemb")
        } else {
            ("Wemb", "Wemb")
        };
        let shape = |n: &str| match i.item(n)?.shape[..] {
            [w, d] if (1..=1 << 20).contains(&w) && (HEADS..=4096).contains(&d) && d % (2 * HEADS) == 0 => Ok((w, d)),
            _ => Err(BAD),
        };
        let ((from_words, d), (words, same)) = (shape(source)?, shape(target)?);
        if d != same {
            return Err(BAD);
        }
        let layers = |kind: &str| {
            (1..=64)
                .take_while(|n| i.all.contains_key(&format!("{kind}_l{n}_ffn_W1")))
                .count()
        };
        let encoder = (1..=layers("encoder"))
            .map(|n| {
                let p = format!("encoder_l{n}");
                Ok((
                    i.attention(&format!("{p}_self"), d)?,
                    i.forward(&format!("{p}_ffn"), d)?,
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let decoder = (1..=layers("decoder"))
            .map(|n| {
                let p = format!("decoder_l{n}");
                Ok((
                    Recurrent {
                        forget: i.linear(&format!("{p}_rnn_Wf"), Some(&format!("{p}_rnn_bf")), d, d)?,
                        input: i.linear(&format!("{p}_rnn_W"), None, d, d)?,
                        norm: i.norm(&format!("{p}_rnn_ffn"), d)?,
                    },
                    i.attention(&format!("{p}_context"), d)?,
                    i.forward(&format!("{p}_ffn"), d)?,
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        if encoder.is_empty() || decoder.is_empty() {
            return Err(BAD);
        }
        // The table of words also turns the result into words. The multiplier for that is packed like weights.
        let fine = i.small(&format!("{target}_QuantMultA"), 1, 1)?;
        let fine = data[fine.rows.start] as i8 as f32 / fine.scale;
        let out = i.product(
            i.small(target, words, d)?,
            fine,
            Some("decoder_ff_logit_out_b"),
            d,
            words,
        )?;
        let (source, target) = (i.small(source, from_words, d)?, i.small(target, words, d)?);
        Ok(Self {
            size: d,
            words,
            source,
            target,
            encoder,
            decoder,
            out,
            data,
        })
    }
    /// Number of pieces that can be read and written.
    pub fn vocabulary(&self) -> (usize, usize) {
        (self.source.rows.len() / self.size, self.words)
    }

    fn weights(&self, r: &Range<usize>) -> &[i8] {
        let b = &self.data[r.clone()];
        // SAFETY: bytes and signed bytes have the same size, alignment and valid values.
        unsafe { std::slice::from_raw_parts(b.as_ptr().cast(), b.len()) }
    }
    fn run(&self, l: &Linear, x: &[f32]) -> Vec<f32> {
        let a: Vec<i16> = x
            .iter()
            .map(|v| (v * l.fine).round_ties_even().clamp(-127.0, 127.0) as i16)
            .collect();
        let mut out = vec![0.0; x.len() / l.from * l.to];
        multiply(&a, l.from, self.weights(&l.weights), l.scale, &mut out);
        if !l.add.is_empty() {
            for o in out.chunks_exact_mut(l.to) {
                o.iter_mut().zip(&l.add).for_each(|(o, b)| *o += b);
            }
        }
        out
    }
    /// The word tables hold rows, so their numbers are taken as they are.
    fn word(&self, t: &Table, id: u32, place: usize, out: &mut Vec<f32>) {
        let d = self.size;
        let from = t.rows.start + id as usize * d;
        let k = (d as f32).sqrt() / t.scale;
        let half = d / 2;
        let step = -(10000f32.ln() / (half as f32 - 1.0));
        out.extend(
            self.weights(&(from..from + d))
                .iter()
                .enumerate()
                .map(|(i, w)| *w as f32 * k + wave(place, i, half, step)),
        );
    }

    fn feed(&self, f: &Forward, x: &mut [f32]) {
        let mut y = self.run(&f.first, x);
        y.iter_mut().for_each(|v| *v = v.max(0.0));
        let y = self.run(&f.second, &y);
        f.norm.add(x, &y);
    }

    /// What the decoder needs to know about each of several texts.
    fn encode(&self, texts: &[Vec<u32>]) -> Vec<Seen> {
        let d = self.size;
        let mut x = vec![];
        for t in texts {
            t.iter()
                .enumerate()
                .for_each(|(i, id)| self.word(&self.source, *id, i, &mut x));
        }
        for (a, f) in &self.encoder {
            let (q, k, v) = (self.run(&a.q, &x), self.run(&a.k, &x), self.run(&a.v, &x));
            let mut got = vec![0.0; x.len()];
            let mut at = 0;
            for t in texts {
                let r = at..at + t.len() * d;
                attend(&q[r.clone()], &k[r.clone()], &v[r.clone()], d, &mut got[r.clone()]);
                at = r.end;
            }
            a.norm.add(&mut x, &self.run(&a.o, &got));
            self.feed(f, &mut x);
        }
        let sides: Vec<_> = self
            .decoder
            .iter()
            .map(|(_, a, _)| (self.run(&a.k, &x), self.run(&a.v, &x)))
            .collect();
        let mut at = 0;
        texts
            .iter()
            .map(|t| {
                let r = at..at + t.len() * d;
                at = r.end;
                Seen {
                    keys: sides.iter().map(|s| s.0[r.clone()].to_vec()).collect(),
                    values: sides.iter().map(|s| s.1[r.clone()].to_vec()).collect(),
                }
            })
            .collect()
    }

    /// Writes a translation of each text, always taking the most likely next piece. Texts are lists of pieces
    /// that finish with the mark for the end. What one text gives does not depend on the others beside it.
    pub fn translate(&self, texts: &[Vec<u32>], end: u32) -> Vec<Written> {
        let d = self.size;
        let mut done = vec![Written::default(); texts.len()];
        let mut lines: Vec<Line> = self
            .encode(texts)
            .into_iter()
            .enumerate()
            .map(|(which, seen)| Line {
                which,
                last: None,
                seen,
                states: vec![vec![0.0; d]; self.decoder.len()],
                most: texts[which].len() * 3 + 16,
            })
            .collect();
        let mut place = 0;
        while !lines.is_empty() {
            let mut x = Vec::with_capacity(lines.len() * d);
            for l in &lines {
                match l.last {
                    Some(id) => self.word(&self.target, id, place, &mut x),
                    None => {
                        let half = d / 2;
                        let step = -(10000f32.ln() / (half as f32 - 1.0));
                        x.extend((0..d).map(|i| wave(place, i, half, step)));
                    }
                }
            }
            for (n, (r, a, f)) in self.decoder.iter().enumerate() {
                let (mut forget, new) = (self.run(&r.forget, &x), self.run(&r.input, &x));
                for ((l, f), new) in lines
                    .iter_mut()
                    .zip(forget.chunks_exact_mut(d))
                    .zip(new.chunks_exact(d))
                {
                    for ((s, f), n) in l.states[n].iter_mut().zip(f).zip(new) {
                        let k = 1.0 / (1.0 + (-*f).exp());
                        *s = k * *s + (1.0 - k) * n;
                        *f = s.max(0.0);
                    }
                }
                r.norm.add(&mut x, &forget);
                let q = self.run(&a.q, &x);
                let mut got = vec![0.0; x.len()];
                for ((l, q), got) in lines.iter().zip(q.chunks_exact(d)).zip(got.chunks_exact_mut(d)) {
                    attend(q, &l.seen.keys[n], &l.seen.values[n], d, got);
                }
                a.norm.add(&mut x, &self.run(&a.o, &got));
                self.feed(f, &mut x);
            }
            let marks = self.run(&self.out, &x);
            place += 1;
            let mut marks = marks.chunks_exact(self.words);
            lines.retain_mut(|l| {
                let (mut best, mut next, mut id) = (f32::NEG_INFINITY, f32::NEG_INFINITY, 0);
                for (i, v) in marks.next().into_iter().flatten().enumerate() {
                    if *v > best {
                        (next, best, id) = (best, *v, i);
                    } else if *v > next {
                        next = *v;
                    }
                }
                let w = &mut done[l.which];
                w.clear += 1.0 / (1.0 + (next - best).exp());
                if id as u32 == end {
                    w.ended = true;
                    return false;
                }
                w.ids.push(id as u32);
                l.last = Some(id as u32);
                w.ids.len() < l.most && !circles(&w.ids)
            });
        }
        for w in &mut done {
            w.clear /= (w.ids.len() + w.ended as usize).max(1) as f32;
        }
        done
    }
}
/// Position in the text, as waves of different lengths.
fn wave(place: usize, i: usize, half: usize, step: f32) -> f32 {
    if i < half {
        (place as f32 * (i as f32 * step).exp()).sin()
    } else {
        (place as f32 * ((i - half) as f32 * step).exp()).cos()
    }
}
/// The same few pieces again and again: the network lost its way and would never stop.
fn circles(ids: &[u32]) -> bool {
    (1..=8).any(|n| {
        let again = if n < 3 { 8 } else { 4 };
        ids.len() >= n * again && {
            let t = &ids[ids.len() - n * again..];
            t.iter().zip(&t[n..]).all(|(a, b)| a == b)
        }
    })
}

/// Every row of `q` collects from `v` according to how well it fits the rows of `k`, in each head by itself.
fn attend(q: &[f32], k: &[f32], v: &[f32], d: usize, out: &mut [f32]) {
    let n = d / HEADS;
    let by = 1.0 / (n as f32).sqrt();
    let mut fit = vec![0.0; k.len() / d];
    for (q, out) in q.chunks_exact(d).zip(out.chunks_exact_mut(d)) {
        for h in 0..HEADS {
            let r = h * n..(h + 1) * n;
            let mut top = f32::NEG_INFINITY;
            for (f, k) in fit.iter_mut().zip(k.chunks_exact(d)) {
                *f = dot(&q[r.clone()], &k[r.clone()]) * by;
                top = top.max(*f);
            }
            let mut all = 0.0;
            for f in &mut fit {
                *f = (*f - top).exp();
                all += *f;
            }
            for (f, v) in fit.iter().zip(v.chunks_exact(d)) {
                add_scaled(&mut out[r.clone()], &v[r.clone()], f / all);
            }
        }
    }
}
impl Norm {
    /// Adds `y` to `x` and brings every row to the same spread.
    fn add(&self, x: &mut [f32], y: &[f32]) {
        let d = self.scale.len();
        for (x, y) in x.chunks_exact_mut(d).zip(y.chunks_exact(d)) {
            x.iter_mut().zip(y).for_each(|(x, y)| *x += y);
            let mean = x.iter().sum::<f32>() / d as f32;
            let spread = (x.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / d as f32 + 1e-9).sqrt();
            for ((x, s), a) in x.iter_mut().zip(&self.scale).zip(&self.add) {
                *x = (*x - mean) / spread * s + a;
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A tiny network with made-up weights in the published format.
    pub fn made(words: usize) -> Vec<u8> {
        let d = 16;
        let mut items: Vec<(String, u64, Vec<usize>, Vec<u8>)> = vec![];
        let mut r = 1u32;
        let mut small = |items: &mut Vec<_>, n: &str, a: usize, b: usize| {
            let mut v: Vec<u8> = (0..a * b)
                .map(|_| {
                    r = r.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    ((r >> 16) % 200) as u8
                })
                .collect();
            v.extend(100f32.to_le_bytes());
            items.push((n.to_owned(), 0x4101, vec![a, b], v));
        };
        let floats = |items: &mut Vec<_>, n: &str, k: usize, x: f32| {
            items.push((n.to_owned(), 0x404, vec![1, k], x.to_le_bytes().repeat(k)));
        };
        small(&mut items, "Wemb", words, d);
        items.push((
            "Wemb_QuantMultA".into(),
            0x4101,
            vec![1, 1],
            [&[127][..], &10f32.to_le_bytes()].concat(),
        ));
        floats(&mut items, "decoder_ff_logit_out_b", words, 0.0);
        let mut linear = |items: &mut Vec<_>, n: &str, a: usize, b: usize| {
            small(items, n, a, b);
            floats(items, &format!("{n}_QuantMultA"), 1, 20.0);
        };
        for p in ["encoder_l1_self", "decoder_l1_context"] {
            for x in ["q", "k", "v", "o"] {
                linear(&mut items, &format!("{p}_W{x}"), d, d);
                floats(&mut items, &format!("{p}_b{x}"), d, 0.1);
            }
            floats(&mut items, &format!("{p}_Wo_ln_scale"), d, 1.0);
            floats(&mut items, &format!("{p}_Wo_ln_bias"), d, 0.0);
        }
        for p in ["encoder_l1_ffn", "decoder_l1_ffn"] {
            linear(&mut items, &format!("{p}_W1"), d, 32);
            linear(&mut items, &format!("{p}_W2"), 32, d);
            floats(&mut items, &format!("{p}_b1"), 32, 0.1);
            floats(&mut items, &format!("{p}_b2"), d, 0.1);
            floats(&mut items, &format!("{p}_ffn_ln_scale"), d, 1.0);
            floats(&mut items, &format!("{p}_ffn_ln_bias"), d, 0.0);
        }
        linear(&mut items, "decoder_l1_rnn_W", d, d);
        linear(&mut items, "decoder_l1_rnn_Wf", d, d);
        floats(&mut items, "decoder_l1_rnn_bf", d, 0.1);
        floats(&mut items, "decoder_l1_rnn_ffn_ln_scale", d, 1.0);
        floats(&mut items, "decoder_l1_rnn_ffn_ln_bias", d, 0.0);
        let settings = "type: transformer\ntransformer-decoder-autoreg: rnn\ndec-cell: ssru\ntransformer-heads: 8\n\
            transformer-ffn-activation: relu\ntransformer-postprocess: dan\ntransformer-preprocess: \"\"\n\
            transformer-postprocess-top: \"\"\ntransformer-train-position-embeddings: false\ntransformer-tied-layers: []\n\0";
        items.push(("special:model.yml".into(), 0x101, vec![settings.len()], settings.into()));
        let mut b = [1u64.to_le_bytes(), (items.len() as u64).to_le_bytes()].concat();
        for (n, t, s, v) in &items {
            for x in [n.len() as u64 + 1, *t, s.len() as u64, v.len() as u64] {
                b.extend(x.to_le_bytes());
            }
        }
        items.iter().for_each(|i| b.extend([i.0.as_bytes(), b"\0"].concat()));
        items
            .iter()
            .flat_map(|i| &i.2)
            .for_each(|s| b.extend((*s as i32).to_le_bytes()));
        b.extend(3u64.to_le_bytes());
        b.extend([0; 3]);
        items.iter().for_each(|i| b.extend(&i.3));
        b
    }

    #[test]
    fn a_text_gives_the_same_alone_and_among_others() {
        let n = Network::read(made(300)).unwrap();
        assert_eq!((n.size, n.vocabulary()), (16, (300, 300)));
        let texts = vec![vec![5, 9, 200, 0], vec![7, 0], vec![299, 3, 3, 3, 12, 40, 0]];
        let all = n.translate(&texts, 0);
        for (t, w) in texts.iter().zip(&all) {
            assert_eq!(&n.translate(std::slice::from_ref(t), 0)[0], w);
            assert!(w.ids.len() <= t.len() * 3 + 16, "a lost network stops");
        }
        assert!(all[0] != all[1]);
    }
    #[test]
    fn damaged_files_give_an_error_and_never_a_crash() {
        let good = made(40);
        for cut in (0..good.len()).step_by(37) {
            assert!(Network::read(good[..cut].to_vec()).is_err(), "{cut}");
        }
        // Wrong sizes in the first table must not lead outside the file.
        for i in 0..2000.min(good.len()) {
            let mut b = good.clone();
            b[i] ^= 0xFF;
            if let Ok(n) = Network::read(b) {
                n.translate(&[vec![1, 0]], 0);
            }
        }
        let at = good.windows(4).position(|w| w == b"ssru").unwrap();
        let mut b = good.clone();
        b[at..at + 4].copy_from_slice(b"lstm");
        assert_eq!(
            Network::read(b).err().unwrap().0,
            "this kind of translation model is not supported"
        );
    }
    #[test]
    fn circles_are_noticed() {
        assert!(circles(&[1, 2, 3, 4, 2, 3, 4, 2, 3, 4, 2, 3, 4]));
        assert!(!circles(&[1, 1, 1, 2, 3, 4, 5, 6, 7, 2, 3, 4, 5, 6]));
    }
}
