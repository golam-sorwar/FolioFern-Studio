//! Which parts of a source are kept, where its moments end up, and one file made of several or several of one.
use super::{
    capture, engine, execute, ffmpeg, local_input, own_input,
    settings::{Container, Settings},
    source::{Chapter, Source},
    streams::{Choice, Deal, Kind},
    Progress,
};
use ff_core::{FfError, Result};
use std::{fmt::Write as _, fs, path::Path};

/// Parts shorter than this hold no picture.
const LEAST: f64 = 0.01;

/// The kept parts of a source, in order, in seconds of the source.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept(pub Vec<(f64, f64)>);

impl Kept {
    pub fn new(s: &Settings, duration: f64) -> Result<Self> {
        if duration > 0. && s.start >= duration {
            return Err(FfError::invalid("trim starts after the end of the source"));
        }
        let end = match s.duration {
            Some(d) if duration > 0. => (s.start + d).min(duration),
            Some(d) => s.start + d,
            None => duration,
        };
        if s.cuts.is_empty() {
            return Ok(Self(vec![(s.start, end)]));
        }
        if duration <= 0. {
            return Err(FfError::invalid("parts can only be removed when the length is known"));
        }
        let mut cuts = s.cuts.clone();
        cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (mut at, mut kept) = (s.start, vec![]);
        for [a, b] in cuts {
            if a - at >= LEAST {
                kept.push((at, a.min(end)));
            }
            at = at.max(b);
        }
        kept.push((at, end));
        kept.retain(|(a, b)| b - a >= LEAST);
        if kept.is_empty() {
            return Err(FfError::invalid("nothing is left after removing these parts"));
        }
        Ok(Self(kept))
    }
    pub fn seconds(&self) -> f64 {
        self.0.iter().map(|(a, b)| b - a).sum()
    }
    pub fn start(&self) -> f64 {
        self.0[0].0
    }
    pub fn end(&self) -> f64 {
        self.0[self.0.len() - 1].1
    }
    /// The first `seconds` from a moment of the source on, for a sample.
    pub fn sample(&self, from: f64, seconds: f64) -> Self {
        let last = self.end();
        let from = if from >= last { self.start() } else { from };
        let mut left = seconds;
        let mut kept = vec![];
        for &(a, b) in &self.0 {
            let a = a.max(from);
            if b - a >= LEAST && left >= LEAST {
                kept.push((a, b.min(a + left)));
                left -= (b - a).min(left);
            }
        }
        if kept.is_empty() {
            kept.push(self.0[0]);
        }
        Self(kept)
    }
    /// Where a stretch of the source stands in the result; nothing for removed parts.
    pub fn place(&self, start: f64, end: f64, speed: f64) -> Vec<(f64, f64)> {
        let (mut before, mut out) = (0., Vec::<(f64, f64)>::new());
        for &(a, b) in &self.0 {
            let (from, to) = (start.max(a), end.min(b));
            if to > from {
                let new = ((before + from - a) / speed, (before + to - a) / speed);
                match out.last_mut() {
                    Some(last) if (last.1 - new.0).abs() < 0.001 => last.1 = new.1,
                    _ => out.push(new),
                }
            }
            before += b - a;
        }
        out
    }
    /// Drops pictures between the parts and closes the gaps. The times of the pictures stay exact.
    pub fn video(&self) -> Vec<String> {
        if self.0.len() < 2 {
            return vec![];
        }
        let base = self.start();
        // Half a millisecond, because some containers round their times to that.
        let near = 0.0005;
        let (mut pick, mut shift, mut last) = (vec![], String::new(), base);
        for &(a, b) in &self.0 {
            pick.push(format!("gte(t,{:.6})*lt(t,{:.6})", a - base - near, b - base - near));
            if a > last {
                let _ = write!(shift, "-{:.6}*gte(T,{:.6})/TB", a - last, a - base - near);
            }
            last = b;
        }
        vec![
            format!("select='{}'", pick.join("+")),
            "settb=AVTB".into(),
            format!("setpts='PTS{shift}'"),
        ]
    }
    /// The same for sound, exact to the sample. `n` keeps the names of several tracks apart.
    pub fn audio(&self, n: usize) -> Option<String> {
        if self.0.len() < 2 {
            return None;
        }
        let (base, count) = (self.start(), self.0.len());
        let whole = self.end() - base;
        // Sound that starts late or has holes is filled first, so that every part lasts as long as its pictures.
        let mut g = format!("aresample=async=1:first_pts=0,apad=whole_dur={whole:.6},asplit={count}");
        for i in 0..count {
            let _ = write!(g, "[s{n}_{i}]");
        }
        for (i, (a, b)) in self.0.iter().enumerate() {
            let _ = write!(
                g,
                ";[s{n}_{i}]atrim=start={:.6}:end={:.6},asetpts=PTS-STARTPTS[t{n}_{i}]",
                a - base,
                b - base
            );
        }
        g.push(';');
        for i in 0..count {
            let _ = write!(g, "[t{n}_{i}]");
        }
        let _ = write!(g, "concat=n={count}:v=0:a=1");
        Some(g)
    }
}

/// Chapters at their new places.
pub fn chapters(source: &Source, kept: &Kept, speed: f64) -> Vec<Chapter> {
    source
        .chapters
        .iter()
        .filter_map(|c| {
            let places = kept.place(c.start, c.end, speed);
            Some(Chapter {
                start: places.first()?.0,
                end: places.last()?.1,
                title: c.title.clone(),
            })
        })
        .filter(|c| c.end - c.start >= 0.05)
        .collect()
}

pub fn write_chapters(list: &[Chapter], to: &Path) -> Result<()> {
    let mut out = String::from(";FFMETADATA1\n");
    for c in list {
        let title: String = c
            .title
            .chars()
            .flat_map(|c| {
                matches!(c, '=' | ';' | '#' | '\\' | '\n')
                    .then_some('\\')
                    .into_iter()
                    .chain([c])
            })
            .collect();
        let ms = |t: f64| (t * 1000.).round() as u64;
        let _ = write!(
            out,
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={title}\n",
            ms(c.start),
            ms(c.end)
        );
    }
    fs::write(to, out)?;
    Ok(())
}

/// Quiet stretches, as pairs of seconds.
fn silences(source: &Source, s: &Settings, progress: &Progress<'_>) -> Result<Vec<(f64, f64)>> {
    if source.count(Kind::Audio) == 0 {
        return Err(FfError::invalid("choose a file with sound"));
    }
    let mut cmd = ffmpeg()?;
    local_input(&mut cmd, &source.path)?;
    let find = format!(
        "silencedetect=noise={}dB:duration={}",
        s.silence_db.unwrap_or(-40.),
        s.silence_seconds.unwrap_or(0.7)
    );
    cmd.args(["-map", "0:a:0", "-af", &find, "-f", "null", "-"]);
    let (fine, said) = capture(cmd, "listening", source.duration, progress)?;
    if !fine {
        return Err(FfError::damaged("the sound could not be read"));
    }
    let after = |line: &str, key: &str| line.split_once(key)?.1.split_whitespace().next()?.parse::<f64>().ok();
    let (mut from, mut out) = (None, vec![]);
    for line in said.lines() {
        if let Some(a) = after(line, "silence_start: ") {
            from = Some(a.max(0.));
        }
        if let (Some(a), Some(b)) = (from, after(line, "silence_end: ")) {
            out.push((a, b));
            from = None;
        }
    }
    if let Some(a) = from {
        out.push((a, source.duration));
    }
    Ok(out)
}

/// A piece of the source and the name it carries in its file name.
pub type Part = (f64, f64, String);

/// Where a file is divided. Pieces by size are found while they are made.
pub fn parts(source: &Source, s: &Settings, progress: &Progress<'_>) -> Result<Vec<Part>> {
    let all = Kept::new(s, source.duration)?;
    let (from, to) = (all.start(), all.end());
    if to - from <= 0. {
        return Err(FfError::invalid("the length of this file is unknown"));
    }
    let mut names = vec![];
    let mut at: Vec<f64> = match s.by.as_str() {
        "count" => {
            let n = s.count.unwrap_or(2);
            (1..n).map(|i| from + (to - from) * i as f64 / n as f64).collect()
        }
        "chapters" => {
            if source.chapters.len() < 2 {
                return Err(FfError::invalid("this file has no chapters"));
            }
            names = source.chapters.iter().map(|c| (c.start, c.title.clone())).collect();
            source.chapters.iter().skip(1).map(|c| c.start).collect()
        }
        "silence" => {
            let found: Vec<f64> = silences(source, s, progress)?
                .iter()
                .filter(|(a, b)| *a > from + 0.05 && *b < to - 0.05)
                .map(|(a, b)| (a + b) / 2.)
                .collect();
            if found.is_empty() {
                return Err(FfError::invalid("no silence was found. Allow louder or shorter pauses"));
            }
            found
        }
        "times" => s.times.clone(),
        _ => {
            let every = s.every.unwrap_or(60.);
            if (to - from) / every > 1000. {
                return Err(FfError::invalid("this would make more than 1,000 files"));
            }
            (1..).map(|i| from + i as f64 * every).take_while(|t| *t < to).collect()
        }
    };
    at.retain(|t| *t > from + 0.05 && *t < to - 0.05);
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| *a - *b < 0.05);
    if at.is_empty() {
        return Err(FfError::invalid("these settings leave the file in one piece"));
    }
    at.insert(0, from);
    at.push(to);
    let digits = (at.len() - 1).to_string().len().max(2);
    Ok(at
        .windows(2)
        .enumerate()
        .map(|(i, w)| {
            let name = names
                .iter()
                .rev()
                .find(|(t, _)| *t <= w[0] + 0.05)
                .map_or("", |(_, n)| n.trim());
            let mut part = format!("{:0digits$}", i + 1);
            if !name.is_empty() {
                part = format!("{part} {name}");
            }
            (w[0], w[1], part)
        })
        .collect())
}

/// The times of the key frames in a stretch. Only that stretch is read, however long the film is.
fn keys(source: &Source, from: f64, to: f64) -> Result<Vec<f64>> {
    Ok(stored_keys(source, from, to)?.into_iter().map(|k| k.0).collect())
}

/// Each with the time at which it is stored, which is earlier when later pictures are shown before it.
fn stored_keys(source: &Source, from: f64, to: f64) -> Result<Vec<(f64, f64)>> {
    let mut cmd = engine("ffprobe")?;
    cmd.args([
        "-select_streams",
        "V:0",
        "-show_entries",
        "packet=pts_time,dts_time,flags:format=start_time",
        "-of",
        "csv",
    ]);
    cmd.arg("-read_intervals").arg(format!("{from:.6}%{to:.6}"));
    local_input(&mut cmd, &source.path)?;
    let out = cmd.output()?;
    let said = String::from_utf8_lossy(&out.stdout);
    let start = said
        .lines()
        .find_map(|l| l.strip_prefix("format,")?.parse::<f64>().ok())
        .unwrap_or_default();
    let mut found: Vec<(f64, f64)> = said
        .lines()
        .filter_map(|l| {
            let mut parts = l.strip_prefix("packet,")?.split(',');
            let (shown, stored, flags) = (parts.next()?, parts.next()?, parts.next()?);
            let shown = shown.parse::<f64>().ok().filter(|_| flags.starts_with('K'))? - start;
            Some((shown, stored.parse::<f64>().map_or(shown, |t| t - start)))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(found)
}

/// Moves every boundary to the closest key frame, so parts that are copied neither overlap nor leave a gap.
pub fn snap(source: &Source, parts: &mut Vec<Part>) -> Result<()> {
    for i in 1..parts.len() {
        let (first, at, last) = (parts[i - 1].0, parts[i].0, parts[i].1);
        let mut found = None;
        // Most files have one within seconds, and only a stretch without any is read further.
        for reach in [10., 60., f64::MAX] {
            let (from, to) = ((at - reach).max(first), (at + reach).min(last));
            found = keys(source, from, to)?
                .into_iter()
                .filter(|t| *t > first + 0.02 && *t < last)
                .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()));
            if found.is_some() || (from <= first && to >= last) {
                break;
            }
        }
        // Without one, this part becomes the end of the part before.
        let at = found.unwrap_or(last);
        parts[i - 1].1 = at;
        parts[i].0 = at;
    }
    parts.retain(|(a, b, _)| b - a > 0.02);
    if parts.len() < 2 {
        return Err(FfError::invalid(
            "this video has no place to divide it without converting. Choose another quality",
        ));
    }
    Ok(())
}

/// The last key frame before `to`, or the first after it when there is none.
pub fn key_before(source: &Source, from: f64, to: f64) -> Result<f64> {
    let last = keys(source, from, to)?.into_iter().rfind(|t| *t > from && *t <= to);
    if let Some(t) = last {
        return Ok(t);
    }
    let next = keys(source, to, source.duration)?.into_iter().find(|t| *t > to);
    Ok(next.unwrap_or(source.duration))
}

/// Copies one stretch without touching pictures or sound.
pub fn copy_part(
    source: &Source,
    (a, b): (f64, f64),
    target: &Container,
    list: &[Choice],
    to: &Path,
    progress: &Progress<'_>,
) -> Result<bool> {
    let film = list.iter().any(|c| c.track.kind == Kind::Video && c.deal != Deal::Lose);
    // Copying stops by the order in which pictures are stored, so the key frame of the next part
    // would slip in when it is stored early. The sound has no such order and goes on to the end.
    let early = if film && b < source.duration {
        let keys = stored_keys(source, b - 0.002, b + 0.01)?;
        keys.iter()
            .find(|k| (k.0 - b).abs() < 0.002)
            .map_or(0., |k| (b - k.1).clamp(0., 1.))
    } else {
        0.
    };
    let mut cmd = ffmpeg()?;
    let ends: &[f64] = if early > 0. { &[b - early, b] } else { &[b] };
    for end in ends {
        if a > 0. {
            // Exactly the key frame: a hair later and players would hide it, as it begins before zero.
            cmd.arg("-ss").arg(format!("{a:.6}"));
        }
        if b < source.duration {
            cmd.arg("-t").arg(format!("{:.6}", end - a - 0.0005));
        }
        local_input(&mut cmd, &source.path)?;
    }
    super::map_from(&mut cmd, target, list, ends.len() - 1);
    cmd.args(["-map_chapters", "-1"]);
    super::finish(&mut cmd, target, to);
    execute(cmd, "splitting", b - a, progress)
}

/// A path as the list for joining writes it. A name with a line break could add a line of its own.
fn listed(path: &Path) -> Result<String> {
    let path = std::path::absolute(path)?;
    path.to_str()
        .filter(|p| !p.contains(char::is_control))
        .map(|p| format!("'{}'", p.replace('\'', r"'\''")))
        .ok_or_else(|| FfError::invalid("rename the files with ordinary letters first"))
}

/// Joins files that were made the same way, copying their pictures one after the other. Sound is stored in
/// blocks that never end exactly with the picture, so it is joined to the sample and written again.
pub fn join_copies(
    clips: &[Source],
    target: &Container,
    list: &[Choice],
    out: &Path,
    progress: &Progress<'_>,
) -> Result<Source> {
    let mut text = String::from("ffconcat version 1.0\n");
    for c in clips {
        let _ = writeln!(text, "file {}\nduration {:.6}", listed(&c.path)?, c.duration);
    }
    let names = out.join("join.txt");
    fs::write(&names, text)?;
    let file = out.join("000000");
    let total = clips.iter().map(|c| c.duration).sum();
    let mut cmd = ffmpeg()?;
    // The files inside the list were opened on their own before, and are held to the same formats.
    // Times stay as they are: sound that begins before zero in the first file must not delay the pictures.
    cmd.args(["-copyts", "-format_whitelist", &format!("concat,{}", super::FORMATS)]);
    own_input(&mut cmd, &names, "concat");
    let kept = || list.iter().filter(|c| c.deal != Deal::Lose);
    let sounds: Vec<&Choice> = kept().filter(|c| c.track.kind == Kind::Audio).collect();
    let mut graph = Vec::new();
    if !sounds.is_empty() {
        for c in clips {
            local_input(&mut cmd, &c.path)?;
        }
        for (n, sound) in sounds.iter().enumerate() {
            let mut pads = String::new();
            for (i, c) in clips.iter().enumerate() {
                graph.push(format!(
                    "[{}:{}]aresample=async=1:first_pts=0,apad=whole_dur={:.6},atrim=end={:.6}[s{n}_{i}]",
                    i + 1,
                    sound.track.index,
                    c.duration,
                    c.duration
                ));
                let _ = write!(pads, "[s{n}_{i}]");
            }
            graph.push(format!("{pads}concat=n={}:v=0:a=1[j{n}]", clips.len()));
        }
        cmd.arg("-filter_complex").arg(graph.join(";"));
    }
    let mut heard = 0;
    for (n, c) in kept().enumerate() {
        if c.track.kind == Kind::Audio {
            cmd.arg("-map").arg(format!("[j{heard}]"));
            heard += 1;
        } else {
            cmd.arg("-map").arg(format!("0:{}", c.track.index));
        }
        super::track_options(&mut cmd, target, n, c);
    }
    super::finish(&mut cmd, target, &file);
    let failed = || FfError::invalid("these files couldn’t be joined as they are. Choose another quality");
    if !execute(cmd, "merging", total, progress)? {
        return Err(failed());
    }
    let texts = kept().filter(|c| c.track.kind == Kind::Text).count();
    let slack = 0.5 + 0.1 * clips.len() as f64;
    super::verify(&file, target, (sounds.len(), texts), (total, slack), progress).map_err(|_| failed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::settings::parse;
    use serde_json::json;

    fn kept(v: serde_json::Value) -> Result<Kept> {
        Kept::new(&parse(&v).unwrap(), 60.)
    }

    #[test]
    #[cfg(unix)]
    fn a_file_name_cannot_add_lines_to_the_list() {
        assert_eq!(listed(Path::new("/a/it's.mp4")).unwrap(), r"'/a/it'\''s.mp4'");
        assert!(listed(Path::new("/a/x\nfile /b/other.mp4")).is_err());
    }

    #[test]
    fn removed_parts_leave_the_rest_in_order() {
        let k = kept(json!({"start":5,"cuts":[[30,40],[0,10],[35,45]]})).unwrap();
        assert_eq!(k.0, [(10., 30.), (45., 60.)]);
        assert_eq!(k.seconds(), 35.);
        // A stretch that spans a removed part stays whole; one inside it disappears.
        assert_eq!(k.place(25., 50., 1.), [(15., 25.)]);
        assert_eq!(k.place(31., 44., 1.), []);
        assert_eq!(k.place(45., 47., 2.), [(10., 11.)]);
        assert_eq!(k.sample(25., 8.).0, [(25., 30.), (45., 48.)]);
        assert!(kept(json!({"cuts":[[0,60]]})).is_err());
        assert!(kept(json!({"start":61})).is_err());
        assert_eq!(kept(json!({"start":10,"duration":100})).unwrap().0, [(10., 60.)]);
    }
}
