//! Bank statements the way banks lay them out: every entry once, in the right columns, proved by the balances.
use ff_convert::*;
use ff_core::*;

/// Pages of Helvetica text. A piece with a negative place ends there instead of starting.
struct Paper {
    pages: Vec<String>,
}
impl Paper {
    fn new() -> Self {
        Self { pages: vec![] }
    }
    fn put(&mut self, x: f32, y: f32, t: &str) {
        let wide = |c: char| match c {
            '0'..='9' | '€' => 0.556,
            '.' | ',' | ' ' => 0.278,
            '-' => 0.333,
            _ => 0.7,
        };
        let x = if x < 0.0 {
            -x - 9.0 * t.chars().map(wide).sum::<f32>()
        } else {
            x
        };
        let t = t.replace('(', "\\(").replace(')', "\\)").replace('€', "\\200");
        *self.pages.last_mut().unwrap() += &format!("BT /F 9 Tf {x} {y} Td ({t}) Tj ET\n");
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32)) {
        *self.pages.last_mut().unwrap() += &format!("{} {} m {} {} l S\n", a.0, a.1, b.0, b.1);
    }
    fn pdf(&self) -> Vec<u8> {
        let n = self.pages.len();
        let kids: String = (0..n).map(|i| format!("{} 0 R ", 4 + i * 2)).collect();
        let mut objects = vec![
            "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
            format!("<</Type/Pages/Count {n}/Kids[{kids}]>>"),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
        ];
        for (i, p) in self.pages.iter().enumerate() {
            objects.push(format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>",
                5 + i * 2
            ));
            objects.push(format!("<</Length {}>>stream\n{p}\nendstream", p.len()));
        }
        let (mut out, mut at) = ("%PDF-1.4\n".to_owned(), vec![]);
        for (i, o) in objects.iter().enumerate() {
            at.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let from = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        at.iter().for_each(|a| out += &format!("{a:010} 00000 n \n"));
        out += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{from}\n%%EOF", at.len() + 1);
        out.into_bytes()
    }
}

struct Entry {
    day: u32,
    name: &'static str,
    more: Option<&'static str>,
    cents: i64,
    balance: i64,
}
/// Entries of one November. Credits are missing from long stretches, as on real accounts.
fn entries(n: usize) -> Vec<Entry> {
    let names = [
        "CORNER SHOP 3120",
        "D/D POWER",
        "ATM 12NOV QUAY",
        "RENT",
        "SHOP-ONLINE EU",
    ];
    let mut balance = 231_055;
    (0..n)
        .map(|i| {
            let cents = if i % 13 == 5 {
                95_000 + i as i64
            } else {
                -(319 + 977 * (i as i64 % 17))
            };
            balance += cents;
            Entry {
                day: 1 + (i * 28 / n) as u32,
                name: names[i % 5],
                more: (i % 3 == 1).then_some(["IE24120309123456", "4 NOV 2026 14.99 GBP @ 0.86"][i / 3 % 2]),
                cents,
                balance,
            }
        })
        .collect()
}
fn money(c: i64) -> String {
    let (a, b) = (c.abs() / 100, c.abs() % 100);
    if a > 999 {
        format!("{},{:03}.{b:02}", a / 1000, a % 1000)
    } else {
        format!("{a}.{b:02}")
    }
}
fn swapped(t: String) -> String {
    t.replace(',', "_").replace('.', ",").replace('_', ".")
}
fn read(p: &Paper) -> Vec<FoundTable> {
    tables::collect(&layout::pages(&p.pdf()).unwrap(), &Default::default())
}
/// Day number, description, amount in cents and balance of every row that has an amount.
fn found(
    t: &FoundTable,
    money: &[(usize, i64)],
    balance: Option<usize>,
    details: usize,
) -> Vec<(i64, String, i64, Option<i64>)> {
    let cell = |r: usize, c: usize| t.cells.iter().find(|x| (x.row, x.column) == (r, c)).unwrap();
    let cents = |r: usize, c: usize| {
        let v = cell(r, c).value.as_ref()?;
        Some((v.parse::<f64>().unwrap() * 100.0).round() as i64)
    };
    (0..t.rows)
        .filter_map(|r| {
            let (c, sign) = money.iter().find(|m| cents(r, m.0).is_some())?;
            Some((
                cell(r, 0)
                    .value
                    .as_ref()
                    .unwrap_or_else(|| panic!("no date in row {r}"))
                    .parse()
                    .unwrap(),
                cell(r, details).text.clone(),
                cents(r, *c)? * sign,
                balance.and_then(|b| cents(r, b)),
            ))
        })
        .collect()
}
fn same(e: &[Entry], got: &[(i64, String, i64, Option<i64>)]) {
    assert_eq!(e.len(), got.len());
    for (e, g) in e.iter().zip(got) {
        // 1 November 2026 is day 46327 of a spreadsheet.
        assert_eq!(g.0, 46_326 + e.day as i64, "{g:?}");
        assert_eq!(
            g.1,
            [Some(e.name), e.more]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert_eq!(g.2, e.cents, "{g:?}");
        assert!(g.3.is_none_or(|b| b == e.balance), "{g:?}");
    }
}
fn note(t: &FoundTable, part: &str) {
    assert!(t.notes.iter().any(|n| n.contains(part)), "{part}: {:?}", t.notes);
}

#[test]
fn a_statement_with_the_date_once_a_day_becomes_one_table() {
    let (e, mut p) = (entries(70), Paper::new());
    let (mut i, mut day) = (0, 0);
    while i < e.len() {
        p.pages.push(String::new());
        let n = p.pages.len();
        for (k, t) in ["ADA EXAMPLE", "12 HARBOUR ROAD"].iter().enumerate() {
            p.put(40.0, 780.0 - 12.0 * k as f32, t);
            p.put(340.0, 780.0 - 12.0 * k as f32, ["Account", "Page"][k]);
            p.put(450.0, 780.0 - 12.0 * k as f32, &["12345-678".into(), n.to_string()][k]);
        }
        for (x, t) in [
            (40.0, "Date"),
            (110.0, "Details"),
            (-370.0, "Debit €"),
            (-455.0, "Credit €"),
            (-545.0, "Balance €"),
        ] {
            p.put(x, 700.0, t);
        }
        p.put(110.0, 684.0, "BALANCE FORWARD");
        p.put(-545.0, 684.0, &money(if i == 0 { 231_055 } else { e[i - 1].balance }));
        let mut y = 671.0;
        while i < e.len() && y > 90.0 {
            if e[i].day != day {
                p.put(40.0, y, &format!("{} Nov 2026", e[i].day));
                day = e[i].day;
            }
            p.put(110.0, y, e[i].name);
            p.put(if e[i].cents < 0 { -370.0 } else { -455.0 }, y, &money(e[i].cents));
            if e.get(i + 1).is_none_or(|x| x.day != day) {
                p.put(-545.0, y, &money(e[i].balance));
            }
            if let Some(m) = e[i].more {
                y -= 12.0;
                p.put(110.0, y, m);
            }
            y -= 12.0;
            i += 1;
        }
        p.put(
            40.0,
            50.0,
            "Example Bank is a made-up bank. Call 01 555 0100 with questions.",
        );
    }
    assert!(p.pages.len() > 1);
    let t = read(&p);
    assert_eq!(t[0].name, "Transactions");
    assert_eq!(t.len(), 2, "the entries and the details of the account");
    let head: Vec<&str> = t[0].cells[..5].iter().map(|c| c.text.as_str()).collect();
    assert_eq!(head, ["Date", "Details", "Debit €", "Credit €", "Balance €"]);
    same(&e, &found(&t[0], &[(2, -1), (3, 1)], Some(4), 1));
    note(&t[0], "printed balances follow from the amounts");
    note(&t[0], "was repeated for");
    assert!(t[0].cells.iter().all(|c| c.doubt.is_empty()));

    // A wrong figure on paper is pointed at and never corrected.
    let right = money(e[69].balance);
    let last = p.pages.last_mut().unwrap();
    *last = last.replace(&format!("({right})"), "(9,999.99)");
    let t = read(&p);
    let wrong: Vec<&str> = t[0]
        .cells
        .iter()
        .filter(|c| !c.doubt.is_empty())
        .map(|c| c.text.as_str())
        .collect();
    assert_eq!(wrong, ["9,999.99"]);
}

#[test]
fn amounts_beside_the_last_line_and_days_without_a_year_are_read() {
    let (e, mut p) = (entries(60), Paper::new());
    let mut i = 0;
    while i < e.len() {
        p.pages.push(String::new());
        p.put(50.0, 790.0, "Statement period: 31 October 2026 to 30 November 2026");
        for (x, a, b) in [(345.0, "Paid", "out"), (425.0, "Paid", "in")] {
            p.put(x, 710.0, a);
            p.put(x, 700.0, b);
        }
        p.put(50.0, 700.0, "Date");
        p.put(110.0, 700.0, "Payment type and details");
        p.put(500.0, 700.0, "Balance");
        let mut y = 684.0;
        while i < e.len() && y > 120.0 {
            p.put(50.0, y, &format!("{:02} Nov", e[i].day));
            p.put(110.0, y, e[i].name);
            if let Some(m) = e[i].more {
                y -= 11.0;
                p.put(110.0, y, m);
            }
            p.put(if e[i].cents < 0 { -395.0 } else { -475.0 }, y, &money(e[i].cents));
            p.put(-545.0, y, &money(e[i].balance));
            y -= 11.0;
            i += 1;
        }
        // Lines between the columns only, so the whole page looks like one row.
        for x in [45.0, 105.0, 340.0, 400.0, 480.0, 550.0] {
            p.line((x, 722.0), (x, y));
        }
        p.line((45.0, 722.0), (550.0, 722.0));
        p.line((45.0, y), (550.0, y));
    }
    let t = read(&p);
    assert_eq!((t.len(), t[0].cells[2].text.as_str()), (1, "Paid out"));
    same(&e, &found(&t[0], &[(2, -1), (3, 1)], Some(4), 1));
    note(&t[0], "The year of the entries was taken from");
    note(&t[0], "All 59 printed balances");
}

#[test]
fn newest_first_with_comma_decimals_and_letters_for_signs() {
    let (mut e, mut p) = (entries(40), Paper::new());
    e.reverse();
    p.pages.push(String::new());
    p.put(50.0, 790.0, "Kontoauszug vom 30.11.2026");
    for (x, t) in [
        (50.0, "Buchung"),
        (100.0, "Valuta"),
        (150.0, "Verwendungszweck"),
        (-450.0, "Betrag EUR"),
        (-550.0, "Saldo EUR"),
    ] {
        p.put(x, 760.0, t);
    }
    for (i, e) in e.iter_mut().enumerate() {
        e.more = None;
        let y = 744.0 - 16.0 * i as f32;
        let day = format!("{:02}.11.", e.day);
        p.put(50.0, y, &day);
        p.put(100.0, y, &day);
        p.put(150.0, y, e.name);
        let mark = |c: i64| format!("{} {}", swapped(money(c)), if c < 0 { "S" } else { "H" });
        p.put(-450.0, y, &mark(e.cents));
        p.put(-550.0, y, &mark(e.balance));
    }
    let t = read(&p);
    same(&e, &found(&t[0], &[(3, 1)], Some(4), 2));
    note(&t[0], "All 39 printed balances");
    let debit = t[0].cells.iter().find(|c| c.text.ends_with(" S")).unwrap();
    assert_eq!(
        debit.format.matches("\" S\"").count(),
        2,
        "shown as printed: {}",
        debit.format
    );
}

#[test]
fn lists_without_headings_and_card_accounts() {
    let (mut e, mut p) = (entries(40), Paper::new());
    e.iter_mut().for_each(|e| e.more = None);
    p.pages.push(String::new());
    for (i, e) in e.iter().enumerate() {
        let y = 780.0 - 13.0 * i as f32;
        p.put(50.0, y, &format!("{:02}NOV26 {}", e.day, e.name));
        p.put(
            -450.0,
            y,
            &format!("{}{}", money(e.cents), if e.cents < 0 { "-" } else { "" }),
        );
        p.put(-540.0, y, &money(e.balance));
    }
    let t = read(&p);
    assert_eq!((t.len(), t[0].rows), (1, 40));
    same(&e, &found(&t[0], &[(2, 1)], Some(3), 1));

    let mut p = Paper::new();
    p.pages.push(String::new());
    p.put(50.0, 790.0, "Statement date 2 Dec 2026");
    for (x, t) in [
        (50.0, "Transaction Date"),
        (140.0, "Description"),
        (-500.0, "Amount (EUR)"),
    ] {
        p.put(x, 760.0, t);
    }
    for (i, e) in e.iter().enumerate() {
        let y = 744.0 - 13.0 * i as f32;
        p.put(50.0, y, &format!("Nov {}", e.day));
        p.put(140.0, y, e.name);
        p.put(
            -500.0,
            y,
            &format!("{}{}", money(e.cents), if e.cents > 0 { " CR" } else { "" }),
        );
    }
    let t = read(&p);
    // On a card account a purchase adds to what is owed.
    same(&e, &found(&t[0], &[(2, -1)], None, 1));
    note(&t[0], "written as negative numbers");
}

#[test]
fn days_that_can_be_read_in_two_ways_stay_text() {
    let list = |days: [&str; 4]| {
        let mut p = Paper::new();
        p.pages.push(String::new());
        for (x, t) in [(50.0, "Date"), (140.0, "Description"), (-500.0, "Amount")] {
            p.put(x, 760.0, t);
        }
        for (i, d) in days.iter().enumerate() {
            let y = 744.0 - 13.0 * i as f32;
            p.put(50.0, y, d);
            p.put(140.0, y, "SHOP");
            p.put(-500.0, y, "12.50");
        }
        p
    };
    let days = |t: &[FoundTable]| -> Vec<(Option<String>, bool)> {
        let c = t[0].cells.iter().filter(|c| c.column == 0 && c.row > 0);
        c.map(|c| (c.value.clone(), c.doubt.is_empty())).collect()
    };
    let p = list(["03/04/2026", "05/06/2026", "07/08/2026", "09/10/2026"]);
    assert_eq!(days(&read(&p)), vec![(None, false); 4]);
    let o = TableOptions {
        dates: DateOrder::DayFirst,
        ..Default::default()
    };
    let t = tables::collect(&layout::pages(&p.pdf()).unwrap(), &o);
    assert_eq!(days(&t)[0], (Some("46115".into()), true));
    // Here only one reading runs forward.
    let t = read(&list(["03/04/2026", "05/04/2026", "04/06/2026", "02/07/2026"]));
    assert_eq!(days(&t)[0], (Some("46115".into()), true));
}

/// Entries from December to January on pages of their own, some of them with a second line of details.
fn over_new_year() -> (Vec<(i64, String, i64, i64)>, Paper) {
    let (mut p, mut balance, mut want) = (Paper::new(), 1_250_000i64, vec![]);
    for page in 0..3 {
        p.pages.push(String::new());
        p.put(50.0, 800.0, "Statement period: 5 December 2025 to 30 January 2026");
        for (x, t) in [
            (50.0, "Date"),
            (110.0, "Details"),
            (-395.0, "Debit"),
            (-475.0, "Credit"),
            (-545.0, "Balance"),
        ] {
            p.put(x, 760.0, t);
        }
        let mut y = 742.0;
        for k in 0..19i64 {
            let i = page * 19 + k;
            // 5 December 2025 is day 45996 of a spreadsheet.
            let day = 45_996 + i;
            let (d, m) = if i < 27 { (5 + i, "Dec") } else { (i - 26, "Jan") };
            let cents = if i % 7 == 3 { 123_456 + i } else { -(1_999 + 13 * i) };
            balance += cents;
            let mut name = format!("Reference 00{:04}", 41 + i);
            p.put(50.0, y, &format!("{d} {m}"));
            p.put(110.0, y, &name);
            p.put(if cents < 0 { -395.0 } else { -475.0 }, y, &money(cents));
            p.put(-545.0, y, &format!("{} CR", money(balance)));
            if i % 6 == 2 {
                y -= 11.0;
                p.put(110.0, y, "Second line of details");
                name += " Second line of details";
            }
            want.push((day, name, cents, balance));
            y -= 20.0;
        }
        p.put(280.0, 40.0, &format!("Page {} of 3", page + 1));
    }
    (want, p)
}

#[test]
fn a_statement_over_new_year_reaches_excel_with_every_entry_and_balance() {
    let (want, p) = over_new_year();
    let l = layout::pages(&p.pdf()).unwrap();
    let t = tables::collect(&l, &Default::default());
    assert_eq!((t.len(), t[0].rows, t[0].parts.len()), (1, want.len() + 1, 3));
    note(&t[0], "All 56 printed balances");
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("s.xlsx");
    std::fs::write(&f, ooxml::xlsx(&t, true).unwrap()).unwrap();
    // Another program reads the finished file.
    let code = "import sys,zipfile,re
import xml.etree.ElementTree as E
n='{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
z=zipfile.ZipFile(sys.argv[1]);s=[]
if 'xl/sharedStrings.xml' in z.namelist():
  s=[''.join(t.text or '' for t in i.iter(n+'t')) for i in E.fromstring(z.read('xl/sharedStrings.xml'))]
for r in E.fromstring(z.read('xl/worksheets/sheet1.xml')).iter(n+'row'):
  v=['']*5
  for c in r.iter(n+'c'):
    x=c.find(n+'v');t=c.get('t');at=ord(re.match('[A-Z]+',c.get('r'))[0])-65
    v[at]=(s[int(x.text)] if t=='s' else ''.join(y.text or '' for y in c.iter(n+'t')) if t=='inlineStr' else x.text if x is not None else '')
  print('|'.join(v))";
    let o = std::process::Command::new("python3")
        .args(["-I", "-c", code])
        .arg(&f)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let s = String::from_utf8(o.stdout).unwrap();
    let rows: Vec<Vec<&str>> = s.lines().map(|l| l.split('|').collect()).collect();
    assert_eq!(rows.len(), want.len() + 1, "{s}");
    let cents = |t: &str| (t.parse::<f64>().unwrap_or(0.0) * 100.0).round() as i64;
    for (w, r) in want.iter().zip(&rows[1..]) {
        assert_eq!(
            (
                r[0].parse().unwrap(),
                r[1].to_owned(),
                cents(r[3]) - cents(r[2]),
                cents(r[4])
            ),
            *w
        );
    }
}

#[test]
fn a_changed_statement_stays_a_statement() {
    let (want, p) = over_new_year();
    let l = layout::pages(&p.pdf()).unwrap();
    let auto = tables::collect(&l, &Default::default());
    let again = |areas: Vec<TableArea>| {
        tables::collect(
            &l,
            &TableOptions {
                areas,
                ..Default::default()
            },
        )
    };
    // The areas that were found give the same table when they come back.
    let same = again(auto[0].parts.clone());
    assert_eq!(
        (&same[0].cells, &same[0].parts, same.len()),
        (&auto[0].cells, &auto[0].parts, 1)
    );
    // Without the line between two entries they share a row, and the amounts are no longer single ones.
    let mut parts = auto[0].parts.clone();
    parts[1].rows.remove(4);
    let less = again(parts);
    assert_eq!(less[0].rows, want.len());
    assert!(less[0].cells.iter().any(|c| c.doubt == "This is not a single amount"));
    // A line between an entry and its second line of details makes two rows.
    let mut parts = auto[0].parts.clone();
    let at = parts[0].rows[2];
    parts[0].rows.insert(3, at + 15.0);
    assert_eq!(again(parts)[0].rows, want.len() + 2);
    // Debits and credits in one column, by taking out the line between them.
    let mut parts = auto[0].parts.clone();
    for p in &mut parts {
        p.columns.remove(2);
    }
    let one = again(parts);
    assert_eq!((one[0].columns, one[0].cells[2].text.as_str()), (4, "Debit Credit"));
    // Parts that are said to stand alone are not joined.
    let mut parts = auto[0].parts.clone();
    parts[1].follows = Some(false);
    let two = again(parts);
    assert_eq!(two.iter().map(|t| t.parts.len()).collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn a_wrong_balance_is_named_and_kept_as_printed() {
    let line = |rows: &[(&str, &str, &str)]| {
        let mut p = Paper::new();
        p.pages.push(String::new());
        for (x, t) in [
            (50.0, "Date"),
            (110.0, "Details"),
            (-395.0, "Amount"),
            (-545.0, "Balance"),
        ] {
            p.put(x, 760.0, t);
        }
        for (i, r) in rows.iter().enumerate() {
            let y = 744.0 - 14.0 * i as f32;
            p.put(50.0, y, r.0);
            p.put(110.0, y, "Fee");
            p.put(-395.0, y, r.1);
            p.put(-545.0, y, r.2);
        }
        read(&p)
    };
    let days = ["1 Nov 2026", "2 Nov 2026", "3 Nov 2026", "4 Nov 2026", "5 Nov 2026"];
    let good = ["99.00", "98.00", "97.00", "96.00", "95.00"];
    let rows = |b: [&'static str; 5]| -> Vec<_> { (0..5).map(|i| (days[i], "-1.00", b[i])).collect() };
    note(&line(&rows(good))[0], "All 4 printed balances");
    let t = line(&rows(["99.00", "98.00", "97.00", "96.00", "59.00"]));
    let c = t[0].cells.iter().find(|c| c.text == "59.00").unwrap();
    assert_eq!(c.value.as_deref(), Some("59.00"));
    assert!(c.doubt.contains("does not follow"));
    // When hardly any balance fits, that is said as well.
    let t = line(&rows(["99.00", "12.00", "45.00", "7.00", "59.00"]));
    note(&t[0], "right column");
}
