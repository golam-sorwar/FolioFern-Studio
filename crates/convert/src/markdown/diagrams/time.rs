//! What follows each other: Gantt charts, timelines and journeys in the Mermaid grammar.
use super::mermaid::{label, Script};
use crate::{
    builtin::{chart::first_day, ink::Seg, lines::Align, numbers},
    markdown::{
        board::{between, circle, on, open, pen, plain, polygon, trouble, Board, Made, Words, GRID, SOFT, TEXT, WHITE},
        charts::{
            format,
            plot::{titles, Scale},
        },
    },
};
use std::collections::{HashMap, HashSet};

const MOST: usize = 1000;

// ---- Gantt ----

#[derive(Debug, Clone, Default)]
struct Task {
    name: String,
    section: Option<usize>,
    from: f64,
    to: f64,
    done: bool,
    active: bool,
    urgent: bool,
    point: bool,
}
fn digits(rest: &mut &str, most: usize) -> Option<i64> {
    let n = rest.bytes().take(most).take_while(u8::is_ascii_digit).count();
    let v = rest[..n].parse().ok()?;
    *rest = &rest[n..];
    Some(v)
}
/// Reads a day in the pattern of the diagram, such as `DD-MM-YYYY`.
fn day(t: &str, pattern: &str) -> Option<f64> {
    const PARTS: [(&str, usize); 12] = [
        ("YYYY", 4),
        ("YY", 2),
        ("MM", 2),
        ("M", 2),
        ("DD", 2),
        ("D", 2),
        ("HH", 2),
        ("H", 2),
        ("mm", 2),
        ("ss", 2),
        ("X", 12),
        ("x", 15),
    ];
    let (mut y, mut m, mut d, mut time) = (None, 1i64, 1i64, 0.0f64);
    let (mut rest, mut p) = (t.trim(), pattern.trim());
    while let Some(c) = p.chars().next() {
        let Some((k, n)) = PARTS.into_iter().find(|f| p.starts_with(f.0)) else {
            rest = rest.strip_prefix(c)?;
            p = &p[c.len_utf8()..];
            continue;
        };
        let v = digits(&mut rest, n)?;
        match k {
            "YYYY" => y = Some(v),
            "YY" => y = Some(2000 + v),
            "MM" | "M" => m = v,
            "DD" | "D" => d = v,
            "HH" | "H" => time += v as f64 / 24.0,
            "mm" => time += v as f64 / 1440.0,
            "ss" => time += v as f64 / 86_400.0,
            "X" => return Some(v as f64 / 86_400.0 + 25_569.0),
            _ => return Some(v as f64 / 86_400_000.0 + 25_569.0),
        }
        p = &p[k.len()..];
    }
    // Hours alone belong to no day.
    let y = y.or_else(|| pattern.starts_with('H').then_some(1970))?;
    if !(1..=12).contains(&m) || d < 1 || time >= 1.0 || !rest.is_empty() {
        return None;
    }
    let at = first_day(y * 12 + m - 1, 'm') + d as f64 - 1.0;
    (at < first_day(y * 12 + m, 'm')).then_some(at + time)
}
/// `3d`, `2w`, `12h` … after a day.
fn later(from: f64, t: &str) -> Option<f64> {
    let t = t.trim();
    let i = t.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let n: f64 = t[..i].parse().ok().filter(|n| *n < 1e6)?;
    let months = |by: f64| {
        let day = from.floor();
        let m = crate::builtin::chart::count(day, 'm');
        first_day(m + by as i64, 'm') + (from - first_day(m, 'm'))
    };
    Some(match &t[i..] {
        "ms" => from + n / 86_400_000.0,
        "s" => from + n / 86_400.0,
        "m" => from + n / 1440.0,
        "h" => from + n / 24.0,
        "d" => from + n,
        "w" => from + 7.0 * n,
        "M" => months(n),
        "y" => months(12.0 * n),
        _ => return None,
    })
}
/// 0 for Monday.
fn weekday(d: f64) -> i64 {
    (d.floor() as i64 - 2).rem_euclid(7)
}
pub fn gantt(s: &Script, b: &mut Board) -> Made<String> {
    const WEEK: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let mut title = s.title.clone();
    let mut pattern = "YYYY-MM-DD".to_owned();
    let mut shown: Option<String> = None;
    let mut inclusive = false;
    let mut free_days: HashSet<i64> = HashSet::new();
    let mut free: HashSet<i64> = HashSet::new();
    let mut kept: HashSet<i64> = HashSet::new();
    let mut weekend = [5, 6];
    let mut sections: Vec<String> = vec![];
    let mut tasks: Vec<Task> = vec![];
    let mut ids: HashMap<String, usize> = HashMap::new();
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "title" => {
                title = label(rest);
                continue;
            }
            "dateFormat" => {
                pattern = rest.to_owned();
                continue;
            }
            "axisFormat" => {
                shown = format::day(rest);
                if shown.is_none() {
                    b.note(l.no, l.at, format!("the pattern “{rest}” is not supported"));
                }
                continue;
            }
            "inclusiveEndDates" => {
                inclusive = true;
                continue;
            }
            "weekend" => {
                weekend = if rest == "friday" { [4, 5] } else { [5, 6] };
                continue;
            }
            "excludes" | "includes" => {
                for d in rest.split([',', ' ']).filter(|d| !d.is_empty()) {
                    let low = d.to_ascii_lowercase();
                    if low == "weekends" {
                        free_days.extend(weekend);
                    } else if let Some(i) = WEEK.iter().position(|w| *w == low) {
                        free_days.insert(i as i64);
                    } else if let Some(v) = day(d, &pattern) {
                        if word == "excludes" { &mut free } else { &mut kept }.insert(v.floor() as i64);
                    } else {
                        return l.bad_at(d, format!("“{d}” is no day in the pattern {pattern}"));
                    }
                }
                continue;
            }
            // The day of printing is no part of the source.
            "todayMarker" | "tickInterval" | "weekday" | "topAxis" => {
                if word != "todayMarker" {
                    b.note(l.no, l.at, format!("“{word}” is not supported and was left out"));
                }
                continue;
            }
            "click" => {
                b.note(l.no, l.at, "links and scripts of a diagram are not followed");
                continue;
            }
            "section" => {
                sections.push(label(rest));
                continue;
            }
            _ => {}
        }
        if free_days.len() == 7 {
            return l.bad("every day of the week is excluded");
        }
        let Some((name, data)) = l.text.split_once(':') else {
            return l.bad("a task is written as Name : id, 2024-01-01, 5d");
        };
        let mut t = Task {
            name: label(name),
            section: sections.len().checked_sub(1),
            ..Default::default()
        };
        let mut parts: Vec<&str> = data.split(',').map(str::trim).collect();
        while let Some(p) = parts.first() {
            match *p {
                "done" => t.done = true,
                "active" => t.active = true,
                "crit" => t.urgent = true,
                "milestone" => t.point = true,
                "vert" => return l.bad_at("vert", "upright marks are not supported"),
                _ => break,
            }
            parts.remove(0);
        }
        let before = tasks.last().map(|t| t.to);
        let (id, start, end) = match parts[..] {
            [e] => (None, None, e),
            [a, e] => (None, Some(a), e),
            [i, a, e] => (Some(i), Some(a), e),
            _ => return l.bad("a task has at most a name, a beginning and an end"),
        };
        let named = |t: &str, last: bool| -> Option<f64> {
            let v =
                t.split_whitespace()
                    .filter_map(|i| ids.get(i))
                    .map(|i| if last { tasks[*i].to } else { tasks[*i].from });
            if last {
                v.reduce(f64::max)
            } else {
                v.reduce(f64::min)
            }
        };
        t.from = match start {
            None => match before {
                Some(v) => v,
                None => return l.bad("the first task needs a beginning"),
            },
            Some(a) => match a.strip_prefix("after ") {
                Some(i) => match named(i, true) {
                    Some(v) => v,
                    None => return l.bad_at(i, format!("no task before this one is called “{}”", i.trim())),
                },
                None => match day(a, &pattern) {
                    Some(v) => v,
                    None => return l.bad_at(a, format!("“{a}” is no day in the pattern {pattern}")),
                },
            },
        };
        let mut worked = false;
        t.to = if let Some(i) = end.strip_prefix("until ") {
            match named(i, false) {
                Some(v) => v,
                None => return l.bad_at(i, format!("no task before this one is called “{}”", i.trim())),
            }
        } else if let Some(v) = day(end, &pattern) {
            v + f64::from(u8::from(inclusive))
        } else if let Some(v) = later(t.from, end) {
            worked = true;
            v
        } else {
            return l.bad_at(
                end,
                format!("“{end}” is neither a day in the pattern {pattern} nor a time such as 5d"),
            );
        };
        if t.to < t.from {
            return l.bad_at(end, "this task ends before it begins");
        }
        if !(-600_000.0..3_000_000.0).contains(&t.from) || !(-600_000.0..3_000_000.0).contains(&t.to) {
            return l.bad("this day is too far away");
        }
        let off = |d: i64| !kept.contains(&d) && (free.contains(&d) || free_days.contains(&weekday(d as f64)));
        if worked && !(free.is_empty() && free_days.is_empty()) {
            // Free days inside of a task make it longer.
            let mut d = t.from.floor() as i64;
            let mut steps = 0;
            while (d as f64) < t.to {
                if off(d) {
                    t.to += 1.0;
                }
                d += 1;
                steps += 1;
                if steps > 40_000 {
                    return l.bad("this task is too long for a plan with free days");
                }
            }
        }
        if let Some(i) = id {
            ids.insert(i.to_owned(), tasks.len());
        }
        tasks.push(t);
        if tasks.len() > MOST {
            return l.bad(format!("more than {MOST} tasks are not drawn"));
        }
    }
    if tasks.is_empty() {
        return Err(trouble(s.first, 0, "there are no tasks to draw"));
    }
    let k = b.size / 9.7;
    let small = b.letters().sized(0.92);
    let mut heads: Vec<Words> = vec![];
    for n in &sections {
        heads.push(b.words(n, b.letters().bold(), 95.0 * k, Align::Start)?);
    }
    let left = heads.iter().map(|h| h.w).fold(0.0, f64::max) + if sections.is_empty() { 0.0 } else { 14.0 * k };
    let lo = tasks.iter().map(|t| t.from).fold(f64::MAX, f64::min);
    let hi = tasks.iter().map(|t| t.to).fold(f64::MIN, f64::max);
    let scale = Scale::days(lo, hi, 't');
    let w = (b.room[0] - left - 8.0 * k).clamp(200.0 * k, 520.0 * k);
    let row = 19.0 * k;
    // Tasks of a section stand together, in the order of the source.
    let mut place = vec![];
    let mut y = 0.0;
    let mut bands = vec![];
    let mut order: Vec<(Option<usize>, Vec<usize>)> = vec![];
    for (i, t) in tasks.iter().enumerate() {
        match order.last_mut().filter(|o| o.0 == t.section) {
            Some(o) => o.1.push(i),
            None => order.push((t.section, vec![i])),
        }
    }
    for (section, list) in order {
        let from = y;
        y += 3.0 * k;
        for i in list {
            place.push((i, y));
            y += row;
        }
        if let Some(h) = section.map(|s| heads[s].h) {
            y = y.max(from + h + 6.0 * k);
        }
        y += 3.0 * k;
        bands.push((section, from, y));
    }
    let high = y;
    for (i, (section, from, to)) in bands.iter().enumerate() {
        if i % 2 == 0 {
            b.rect([0.0, *from, left + w, to - from], 0.0, Some(b.theme.group), None);
        }
        if let Some(s) = section {
            let h = heads[*s].clone();
            b.put(h.clone(), 5.0 * k, (from + to - h.h) / 2.0);
        }
    }
    let x = |d: f64| left + w * scale.at(d);
    let mut last = f64::MIN;
    for (at, t) in scale.ticks((w / (62.0 * k)) as usize, shown.as_deref()) {
        let x = left + w * at;
        b.rule((x, 0.0), (x, high), pen(GRID, 0.6 * k));
        let t = b.words(&t, small.colour(SOFT), 100.0 * k, Align::Centre)?;
        if x - t.w / 2.0 > last {
            last = x + t.w / 2.0 + 2.0 * k;
            b.put(t.clone(), x - t.w / 2.0, high + 3.0 * k);
        }
    }
    b.rule((left, high), (left + w, high), pen(SOFT, 0.9 * k));
    const URGENT: [u8; 3] = [192, 40, 40];
    let write = |v: f64| {
        let code = if (v - v.round()).abs() < 1e-6 {
            "yyyy-mm-dd"
        } else {
            "yyyy-mm-dd hh:mm"
        };
        numbers::show(v + 1e-7, code, false).text
    };
    b.table = vec![["Section", "Task", "From", "To", "State"].map(str::to_owned).to_vec()];
    for (i, y) in place {
        let t = &tasks[i];
        let mut state = vec![];
        for (yes, word) in [
            (t.done, "done"),
            (t.active, "active"),
            (t.urgent, "critical"),
            (t.point, "milestone"),
        ] {
            if yes {
                state.push(word);
            }
        }
        let section = t.section.map(|s| plain(&sections[s])).unwrap_or_default();
        b.table.push(vec![
            section,
            plain(&t.name),
            write(t.from),
            write(t.to),
            state.join(", "),
        ]);
        let fill = match (t.done, t.active) {
            (true, _) => [214, 217, 221],
            (_, true) => between(b.theme.fill, b.theme.edge, 0.35),
            _ => b.theme.fill,
        };
        let edge = if t.urgent { URGENT } else { b.theme.edge };
        let line = pen(edge, if t.urgent { 1.6 } else { 0.9 } * k);
        let (x0, x1) = (x(t.from), x(t.to));
        let h = row - 4.0 * k;
        let (inner, end, start);
        if t.point {
            let m = (x0 + x1) / 2.0;
            let r = h * 0.45;
            let c = y + h / 2.0;
            b.path(
                polygon(&[(m, c - r), (m + r, c), (m, c + r), (m - r, c)]),
                Some(edge),
                Some(line),
            );
            (inner, start, end) = (0.0, m - r, m + r);
        } else {
            let bar = (x1 - x0).max(1.5 * k);
            b.rect([x0, y, bar, h], 2.0 * k, Some(fill), Some(line));
            (inner, start, end) = (bar - 6.0 * k, x0, x0 + bar);
        }
        b.spot(
            [start, y, end - start, h],
            format!("{}\n{} – {}", plain(&t.name), write(t.from), write(t.to)),
        );
        let set = b.words(&t.name, small.colour(on(fill)), f64::MAX, Align::Start)?;
        let ty = y + (h - set.h) / 2.0;
        if set.w <= inner {
            b.put(set.clone(), start + (end - start - set.w) / 2.0, ty);
            continue;
        }
        // Beside its bar, on the side with more room.
        let after = left + w - end > start - left || set.w + 4.0 * k <= left + w - end;
        let room = if after { left + w - end } else { start - left } - 4.0 * k;
        let set = b.words(&t.name, small, f64::MAX, Align::Start)?;
        if after {
            b.put(set, end + 4.0 * k, ty);
        } else if set.w <= room {
            b.put(set.clone(), start - 4.0 * k - set.w, ty);
        } else {
            b.put(set, left + w + 4.0 * k, ty);
        }
    }
    titles(b, &plain(&title), "", (left + w) / 2.0, left + w)?;
    Ok(format!(
        "Plan{} with {} tasks from {} to {}",
        if title.is_empty() {
            String::new()
        } else {
            format!(" “{}”", plain(&title))
        },
        tasks.len(),
        write(lo),
        write(hi)
    ))
}

// ---- timelines and journeys ----

/// Puts columns under each other in rows that fit on the page. Gives for each its row and place in it.
fn rows(n: usize, wide: f64, room: f64) -> usize {
    ((room / wide).floor() as usize).clamp(1, n.max(1))
}
pub fn timeline(s: &Script, b: &mut Board) -> Made<String> {
    struct Period {
        name: String,
        section: Option<usize>,
        events: Vec<String>,
    }
    let mut title = s.title.clone();
    let mut sections: Vec<String> = vec![];
    let mut all: Vec<Period> = vec![];
    let mut count = 0;
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "title" => {
                title = label(rest);
                continue;
            }
            "section" => {
                sections.push(label(rest));
                continue;
            }
            _ => {}
        }
        let mut parts = l.text.split(" : ").flat_map(|p| p.split(": ")).map(str::trim);
        let own = l.text.starts_with(':');
        let name = if own { None } else { parts.next() };
        if let Some(n) = name {
            all.push(Period {
                name: label(n),
                section: sections.len().checked_sub(1),
                events: vec![],
            });
        }
        let Some(p) = all.last_mut() else {
            return l.bad("an event needs a time before it");
        };
        let events: Vec<String> = parts
            .map(|e| label(e.trim_start_matches(':')))
            .filter(|e| !e.is_empty())
            .collect();
        count += events.len();
        p.events.extend(events);
        if all.len() > MOST || count > 2 * MOST {
            return l.bad(format!("more than {MOST} times are not drawn"));
        }
    }
    if all.is_empty() {
        return Err(trouble(s.first, 0, "there are no times to draw"));
    }
    let k = b.size / 9.7;
    let (wide, gap) = (104.0 * k, 8.0 * k);
    let per = rows(all.len(), wide + gap, b.room[0] + gap);
    let mut y = 0.0;
    for (r, row) in all.chunks(per).enumerate() {
        // Sections run over their columns.
        let mut high = 0.0f64;
        let mut runs: Vec<(usize, usize, usize)> = vec![];
        for (i, p) in row.iter().enumerate() {
            if let Some(s) = p.section {
                match runs.last_mut().filter(|r| r.0 == s && r.2 == i) {
                    Some(r) => r.2 = i + 1,
                    None => runs.push((s, i, i + 1)),
                }
            }
        }
        let mut heads = vec![];
        for (s, a, z) in runs {
            let w = (z - a) as f64 * (wide + gap) - gap;
            let c = b.theme.hue(s);
            let t = b.words(
                &sections[s],
                b.letters().bold().colour(on(c)),
                w - 8.0 * k,
                Align::Centre,
            )?;
            high = high.max(t.h + 8.0 * k);
            heads.push((a, w, c, t));
        }
        for (a, w, c, t) in heads {
            let x = a as f64 * (wide + gap);
            b.rect([x, y, w, high], 2.0 * k, Some(c), None);
            b.centre(t, x + w / 2.0, y + high / 2.0);
        }
        let mut top = y + if high > 0.0 { high + 6.0 * k } else { 0.0 };
        let mut names = vec![];
        for p in row {
            names.push(b.words(&p.name, b.letters().bold(), wide - 10.0 * k, Align::Centre)?);
        }
        let high = names.iter().map(|n| n.h).fold(0.0, f64::max) + 10.0 * k;
        let colour = |i: usize, p: &Period| p.section.unwrap_or(r * per + i);
        for (i, (n, p)) in names.into_iter().zip(row).enumerate() {
            let x = i as f64 * (wide + gap);
            let c = b.theme.hue(colour(i, p));
            b.rect(
                [x, top, wide, high],
                2.0 * k,
                Some(between(WHITE, c, 0.3)),
                Some(pen(c, 1.0 * k)),
            );
            b.centre(n, x + wide / 2.0, top + high / 2.0);
        }
        top += high;
        // The line of time.
        let line = top + 9.0 * k;
        let end = row.len() as f64 * (wide + gap) - gap;
        b.rule((0.0, line), (end + 3.0 * k, line), pen(b.theme.line, 1.6 * k));
        let e = end + 9.0 * k;
        b.path(
            polygon(&[(e, line), (e - 7.0 * k, line - 3.5 * k), (e - 7.0 * k, line + 3.5 * k)]),
            Some(b.theme.line),
            None,
        );
        let mut deep = line;
        for (i, p) in row.iter().enumerate() {
            let x = i as f64 * (wide + gap);
            let c = b.theme.hue(colour(i, p));
            let m = x + wide / 2.0;
            let mut at = line + 9.0 * k;
            for (j, e) in p.events.iter().enumerate() {
                let t = b.words(e, b.letters().sized(0.94), wide - 10.0 * k, Align::Centre)?;
                let h = t.h + 8.0 * k;
                let from = if j == 0 { line } else { at - 5.0 * k };
                b.rule((m, from), (m, at), pen(between(WHITE, c, 0.8), 1.0 * k));
                b.rect(
                    [x, at, wide, h],
                    2.0 * k,
                    Some(between(WHITE, c, 0.12)),
                    Some(pen(between(WHITE, c, 0.8), 0.7 * k)),
                );
                b.centre(t, m, at + h / 2.0);
                at += h + 5.0 * k;
            }
            b.path(circle(m, line, 3.4 * k), Some(c), Some(pen(WHITE, 1.0 * k)));
            deep = deep.max(at);
        }
        y = deep + 12.0 * k;
    }
    let w = per as f64 * (wide + gap) - gap;
    titles(b, &plain(&title), "", w / 2.0, w.max(260.0 * k))?;
    let list: Vec<String> = all
        .iter()
        .take(20)
        .map(|p| {
            format!(
                "{}: {}",
                plain(&p.name),
                p.events.iter().map(|e| plain(e)).collect::<Vec<_>>().join(", ")
            )
        })
        .collect();
    Ok(format!("Timeline. {}", list.join("; ")))
}

pub fn journey(s: &Script, b: &mut Board) -> Made<String> {
    struct Step {
        name: String,
        score: f64,
        who: Vec<usize>,
        section: Option<usize>,
    }
    let mut title = s.title.clone();
    let mut sections: Vec<String> = vec![];
    let mut people: Vec<String> = vec![];
    let mut all: Vec<Step> = vec![];
    for l in &s.lines {
        let (word, rest) = l.word();
        match word {
            "title" => {
                title = label(rest);
                continue;
            }
            "section" => {
                sections.push(label(rest));
                continue;
            }
            _ => {}
        }
        let mut p = l.text.split(':').map(str::trim);
        let (Some(name), Some(score)) = (p.next(), p.next()) else {
            return l.bad("a step is written as Name: 4: Anna, Ben");
        };
        let Some(v) = score.parse::<f64>().ok().filter(|v| (0.0..=5.0).contains(v)) else {
            return l.bad_at(score, format!("“{score}” is no score from 0 to 5"));
        };
        let mut who = vec![];
        for n in p
            .next()
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let i = people.iter().position(|p| p == n).unwrap_or_else(|| {
                people.push(n.to_owned());
                people.len() - 1
            });
            if !who.contains(&i) {
                who.push(i);
            }
        }
        all.push(Step {
            name: label(name),
            score: v,
            who,
            section: sections.len().checked_sub(1),
        });
        if all.len() > MOST || people.len() > 50 {
            return l.bad(format!("more than {MOST} steps or 50 persons are not drawn"));
        }
    }
    if all.is_empty() {
        return Err(trouble(s.first, 0, "there are no steps to draw"));
    }
    let k = b.size / 9.7;
    let (wide, gap) = (78.0 * k, 7.0 * k);
    let per = rows(all.len(), wide + gap, b.room[0] + gap);
    let mut y = 0.0;
    b.table = vec![["Section", "Step", "Score", "Persons"].map(str::to_owned).to_vec()];
    for row in all.chunks(per) {
        let mut heads: Vec<(usize, usize, usize)> = vec![];
        for (i, p) in row.iter().enumerate() {
            if let Some(s) = p.section {
                match heads.last_mut().filter(|r| r.0 == s && r.2 == i) {
                    Some(r) => r.2 = i + 1,
                    None => heads.push((s, i, i + 1)),
                }
            }
        }
        let mut sets = vec![];
        for (s, a, z) in heads {
            let w = (z - a) as f64 * (wide + gap) - gap;
            let c = b.theme.hue(s);
            sets.push((
                a,
                w,
                c,
                b.words(
                    &sections[s],
                    b.letters().bold().colour(on(c)),
                    w - 6.0 * k,
                    Align::Centre,
                )?,
            ));
        }
        let high = sets.iter().map(|s| s.3.h + 8.0 * k).fold(0.0, f64::max);
        for (a, w, c, t) in sets {
            let x = a as f64 * (wide + gap);
            b.rect([x, y, w, high], 2.0 * k, Some(c), None);
            b.centre(t, x + w / 2.0, y + high / 2.0);
        }
        let mut top = y + if high > 0.0 { high + 5.0 * k } else { 0.0 };
        let mut names = vec![];
        for p in row {
            names.push(b.words(&p.name, b.letters().sized(0.94), wide - 8.0 * k, Align::Centre)?);
        }
        let high =
            names.iter().map(|n| n.h).fold(0.0, f64::max) + 9.0 * k + if people.is_empty() { 0.0 } else { 8.0 * k };
        let deep = 92.0 * k;
        let ground = top + high + 12.0 * k + deep;
        let end = row.len() as f64 * (wide + gap) - gap;
        // Lines for the scores, so that the height can be read.
        for v in 0..=5 {
            let g = ground - deep * v as f64 / 5.0;
            b.rule((0.0, g), (end, g), pen(GRID, 0.6 * k));
            let t = b.words(
                &v.to_string(),
                b.letters().sized(0.85).colour(SOFT),
                30.0 * k,
                Align::End,
            )?;
            b.put(t.clone(), -t.w - 4.0 * k, g - t.h / 2.0);
        }
        let mut faces = vec![];
        for (i, (n, p)) in names.into_iter().zip(row).enumerate() {
            let x = i as f64 * (wide + gap);
            let c = p.section.map_or(b.theme.edge, |s| b.theme.hue(s));
            b.rect(
                [x, top, wide, high],
                2.0 * k,
                Some(between(WHITE, c, 0.14)),
                Some(pen(c, 0.8 * k)),
            );
            for (j, w) in p.who.iter().enumerate() {
                let x = x + 8.0 * k + j as f64 * 8.5 * k;
                if x < i as f64 * (wide + gap) + wide - 4.0 * k {
                    b.path(
                        circle(x, top + 7.0 * k, 3.4 * k),
                        Some(b.theme.hue(*w)),
                        Some(pen(WHITE, 0.6 * k)),
                    );
                }
            }
            let down = if people.is_empty() { 0.0 } else { 4.0 * k };
            b.centre(n, x + wide / 2.0, top + high / 2.0 + down);
            let m = x + wide / 2.0;
            let f = ground - deep * p.score / 5.0;
            let mut line = pen(SOFT, 0.7 * k);
            line.dash = vec![2.0 * k, 2.0 * k];
            b.rule((m, top + high), (m, f), line);
            faces.push((m, f, p.score));
            let who: Vec<&str> = p.who.iter().map(|w| people[*w].as_str()).collect();
            b.spot(
                [x, top, wide, ground - top],
                format!("{}: {}\n{}", plain(&p.name), p.score, who.join(", ")),
            );
            let section = p.section.map(|s| plain(&sections[s])).unwrap_or_default();
            b.table
                .push(vec![section, plain(&p.name), p.score.to_string(), who.join(", ")]);
        }
        let points: Vec<_> = faces.iter().map(|f| (f.0, f.1)).collect();
        if points.len() > 1 {
            b.path(open(&points), None, Some(pen(b.theme.edge, 1.2 * k)));
        }
        for (x, f, v) in faces {
            let r = 7.5 * k;
            b.path(circle(x, f, r), Some(b.theme.note), Some(pen(TEXT, 0.8 * k)));
            for s in [-1.0, 1.0] {
                b.path(circle(x + s * 2.6 * k, f - 2.0 * k, 0.8 * k), Some(TEXT), None);
            }
            // The mouth follows the score.
            let bend = (v - 2.5) * 1.5 * k;
            let m = f + 2.8 * k - bend * 0.25;
            b.path(
                vec![
                    Seg::M(x - 3.0 * k, m),
                    Seg::C(x - 1.5 * k, m + bend, x + 1.5 * k, m + bend, x + 3.0 * k, m),
                ],
                None,
                Some(pen(TEXT, 0.9 * k)),
            );
        }
        top = ground;
        y = top + 16.0 * k;
    }
    let w = per as f64 * (wide + gap) - gap;
    let mut x = 0.0;
    for (i, n) in people.iter().enumerate() {
        let t = b.words(
            &crate::markdown::board::raw(n),
            b.letters().sized(0.92),
            w,
            Align::Start,
        )?;
        if x > 0.0 && x + t.w + 12.0 * k > w {
            x = 0.0;
            y += t.h + 2.0 * k;
        }
        b.path(circle(x + 4.0 * k, y + t.h / 2.0, 3.6 * k), Some(b.theme.hue(i)), None);
        let own = t.w;
        b.put(t, x + 11.0 * k, y);
        x += own + 24.0 * k;
    }
    if people.len() > 8 {
        b.note(s.first, 0, format!("{} persons share 8 colours", people.len()));
    }
    titles(b, &plain(&title), "", w / 2.0, w.max(260.0 * k))?;
    let list: Vec<String> = all
        .iter()
        .take(20)
        .map(|p| format!("{} {}", plain(&p.name), p.score))
        .collect();
    Ok(format!("Journey with scores from 0 to 5: {}", list.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_follow_the_pattern_of_the_plan() {
        assert_eq!(day("2024-02-29", "YYYY-MM-DD"), Some(45_351.0));
        assert_eq!(day("29.02.2024 12:00", "DD.MM.YYYY HH:mm"), Some(45_351.5));
        assert_eq!(day("2023-02-29", "YYYY-MM-DD"), None);
        assert_eq!(day("2024-02-29x", "YYYY-MM-DD"), None);
        assert_eq!(later(45_351.0, "1M"), day("2024-03-29", "YYYY-MM-DD"));
        assert_eq!(later(1.0, "2w"), Some(15.0));
        assert_eq!(later(1.0, "é"), None);
        assert_eq!(weekday(45_351.0), 3);
    }
}
