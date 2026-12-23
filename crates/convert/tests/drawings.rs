//! Diagrams, charts and maps. With QH_KEEP set, what is made is left in that folder to be looked at.
use ff_convert::markdown::figure::{self, export, Ask, Kind, Shelf};
use ff_pdf::{
    font::{self, Style},
    Pdfium,
};

fn ask<'a>(language: &'a str, source: &'a str) -> Ask<'a> {
    Ask {
        language,
        info: language,
        source,
        width: 483.0,
        height: 730.0,
        size: 11.0,
        files: &[],
    }
}
/// Whether this computer has a font for a text. What is drawn without one has to say so.
fn has_font(text: &str) -> bool {
    text.is_ascii() || !font::covering(text, Style::default()).is_empty()
}
fn keep(name: &str, bytes: &[u8]) {
    if let Some(d) = std::env::var_os("QH_KEEP") {
        std::fs::write(std::path::Path::new(&d).join(name), bytes).unwrap();
    }
}
/// Draws in every format and checks what a reader can check: the words are there, stand inside the page and
/// apart from each other, nothing touches the edge, and the files hold no address and no script.
fn check(name: &str, a: &Ask, words: &[&str]) -> String {
    let svg = export(a, Kind::Svg).unwrap_or_else(|t| panic!("{name}: {t:?}"));
    keep(&format!("{name}.svg"), &svg);
    let svg = String::from_utf8(svg).unwrap();
    let x = roxmltree::Document::parse(&svg).unwrap_or_else(|e| panic!("{name}: {e}"));
    let size = |k: &str| -> f64 {
        let v = x.root_element().attribute(k).unwrap();
        v.trim_end_matches("pt").parse().unwrap()
    };
    let (w, h) = (size("width"), size("height"));
    for n in x.descendants() {
        assert!(
            !matches!(n.tag_name().name(), "script" | "image" | "foreignObject"),
            "{name}"
        );
        for at in n.attributes() {
            assert!(
                at.name() != "href" || at.value().starts_with('#'),
                "{name}: {}",
                at.value()
            );
            assert!(
                !at.name().starts_with("on") && !at.value().contains("://"),
                "{name}: {}",
                at.value()
            );
            assert!(
                !at.value().contains("NaN") && !at.value().contains("inf"),
                "{name}: {}",
                at.value()
            );
        }
    }
    let pdf = export(a, Kind::Pdf).unwrap();
    keep(&format!("{name}.pdf"), &pdf);
    let v = Pdfium::get().unwrap().open(pdf, None).unwrap();
    let (pw, ph) = v.size(0).unwrap();
    assert!(
        (pw as f64 - w).abs() < 0.1 && (ph as f64 - h).abs() < 0.1,
        "{name}: {pw} {ph} {w} {h}"
    );
    let text = v.text(0).unwrap();
    let plain = text.plain().split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = Shelf::default().show(1, a).shown.unwrap();
    for x in words {
        if has_font(x) {
            assert!(plain.contains(x), "{name}: “{x}” is missing in {plain}");
        } else {
            let said = |c: char| shown.notes.iter().any(|n| n.message.contains(c));
            assert!(
                x.chars().all(said) && !plain.contains(x),
                "{name}: nothing tells that “{x}” is missing"
            );
            assert!(plain.contains('\u{FFFD}'), "{name}: {plain}");
        }
    }
    let all = text.words();
    for (i, a) in all.iter().enumerate() {
        let r = a.area;
        assert!(
            r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= pw + 0.5 && r.y + r.h <= ph + 0.5,
            "{name}: {a:?}"
        );
        for b in &all[i + 1..] {
            let q = b.area;
            let x = (r.x + r.w).min(q.x + q.w) - r.x.max(q.x);
            let y = (r.y + r.h).min(q.y + q.h) - r.y.max(q.y);
            assert!(x < 1.0 || y < 1.5, "{name}: {a:?} lies on {b:?}");
        }
    }
    let png = export(a, Kind::Png(144.0)).unwrap();
    keep(&format!("{name}.png"), &png);
    let i = image::load_from_memory(&png).unwrap().into_rgb8();
    let near = |a: u32, b: f64| (a as f64 - b * 2.0).abs() <= 2.0;
    assert!(
        near(i.width(), w) && near(i.height(), h),
        "{name}: {} {}",
        i.width(),
        i.height()
    );
    let (iw, ih) = (i.width(), i.height());
    let edge = i
        .enumerate_pixels()
        .filter(|(x, y, _)| *x == 0 || *y == 0 || x + 1 == iw || y + 1 == ih);
    assert!(
        edge.into_iter().all(|(_, _, p)| p.0.iter().all(|c| *c > 200)),
        "{name}: something is cut off"
    );
    plain
}
/// The font of a label is Latin. Letters of a taller font must not touch those of the next line.
#[test]
fn lines_of_tall_scripts_stay_apart() {
    for (name, text) in [
        (
            "hindi",
            "यह एक लंबा शीर्षक है जो दो या तीन पंक्तियों में टूट जाता है और फिर भी पढ़ा जा सकता है",
        ),
        ("thai", "ป้ายชื่อนี้ยาวมาก<br/>จึงต้องขึ้นบรรทัดใหม่<br/>ที่นี่ปู่ผู้ใหญ่"),
        ("burmese", "ဤခေါင်းစဉ်သည်<br/>အလွန်ရှည်သည်<br/>ကြိုးစားပါ"),
        (
            "japanese",
            "漢字のラベルはとても長いので折り返されます、たぶん二行か三行になる",
        ),
    ] {
        if !has_font(&text.replace("<br/>", "")) {
            continue;
        }
        let source = format!("flowchart TB\n  a[\"{text}\"]\n");
        let a = ask("mermaid", &source);
        keep(&format!("tall-{name}.png"), &export(&a, Kind::Png(144.0)).unwrap());
        let v = Pdfium::get()
            .unwrap()
            .open(export(&a, Kind::Pdf).unwrap(), None)
            .unwrap();
        // A raised sign makes a word's box taller, so the lowest boxes are as tall as the font.
        let all: Vec<_> = v.text(0).unwrap().words().iter().map(|w| w.area).collect();
        let tall = all.iter().map(|a| a.h).fold(f32::MAX, f32::min);
        let mut tops: Vec<_> = all.iter().filter(|a| a.h < tall + 0.1).map(|a| a.y).collect();
        tops.sort_by(f32::total_cmp);
        tops.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        assert!(tops.len() > 1, "{name}: {all:?}");
        for t in tops.windows(2) {
            assert!(
                t[1] - t[0] > tall - 0.5,
                "{name}: lines {tops:?} of letters {tall} tall"
            );
        }
    }
}
/// One glyph begins many syllables. Each of them is found and copied as it was written.
#[test]
fn syllables_that_share_a_letter_read_as_written() {
    for text in [
        "ป้ายชื่อนี้ยาวมาก ที่นี่ปู่ผู้ใหญ่ น้ำ นา",
        "हिन्दी हम हो पढ़ा पानी",
        "ကြိုးစားပါ ကား ကို",
        "বাংলা কি কা কে লেখা",
    ] {
        if !text.split_whitespace().all(has_font) {
            continue;
        }
        let source = format!("flowchart TB\n  a[\"{text}\"]\n");
        let v = Pdfium::get()
            .unwrap()
            .open(export(&ask("mermaid", &source), Kind::Pdf).unwrap(), None)
            .unwrap();
        let read = v.text(0).unwrap().plain();
        // Where words are apart is a guess of the reader. Letters are not.
        let letters = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(letters(&read), letters(text));
    }
}
/// Broken sources give a place inside of themselves, and random ones end without a crash.
fn stir(language: &str, samples: &[&str], rounds: usize) {
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    let mut dice = move |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 9) as usize % n.max(1)
    };
    const BITS: [&str; 34] = [
        "\n",
        " ",
        "-",
        ">",
        "--",
        "[",
        "]",
        "(",
        ")",
        "{",
        "}",
        "\"",
        ":",
        ";",
        ",",
        "|",
        "0",
        "-1",
        "1e308",
        "9999999999",
        "é",
        "漢",
        "ب",
        "\t",
        "%%",
        "#",
        "&",
        "<br>",
        "end",
        "title",
        "\\",
        "/",
        "\u{0}",
        "x",
    ];
    let started = std::time::Instant::now();
    for round in 0..rounds {
        let mut c: Vec<char> = samples[dice(samples.len())].chars().collect();
        for _ in 0..1 + dice(6) {
            let at = dice(c.len() + 1);
            match dice(4) {
                0 => {
                    let end = (at + dice(12)).min(c.len());
                    c.drain(at..end);
                }
                1 => {
                    let end = (at + dice(60)).min(c.len());
                    let part: Vec<char> = c[at..end].to_vec();
                    let to = dice(c.len() + 1);
                    c.splice(to..to, part);
                }
                2 => c.truncate(at.max(3)),
                _ => {
                    c.splice(at..at, BITS[dice(BITS.len())].chars());
                }
            }
        }
        let source: String = c.into_iter().collect();
        if let Err(t) = export(&ask(language, &source), Kind::Svg) {
            let lines: Vec<&str> = source.split('\n').collect();
            assert!(t.line < lines.len().max(1), "{t:?} in {source:?}");
            assert!(!t.message.is_empty());
        }
        assert!(
            started.elapsed().as_secs() < 240,
            "round {round} took too long: {source:?}"
        );
    }
}
fn fails(language: &str, source: &str) -> (usize, usize, String) {
    let t = export(&ask(language, source), Kind::Svg).expect_err(source);
    (t.line, t.column, t.message)
}

const FLOW: &str = "flowchart TD\n  A[Start here] --> B{Is it working?}\n  B -- Yes --> C(Great)\n  B -->|No, not yet| D[[Look at the log]]\n  D --> E[(Database)]\n  E -.-> B\n  C ==> F((End))\n  C --> G>A flag]\n  G --- H{{Six}}\n  H --o I[/In/]\n  H --x J[\\Out\\]\n  A --> F\n  I --> I\n  J -->|again and again| J\n";
const GROUPS: &str = "graph LR\n  subgraph one [First group]\n    a1 --> a2\n    a2 --> a3\n  end\n  subgraph two [Second group with a long title]\n    direction TB\n    b1 --> b2\n    b1 --> b3\n  end\n  subgraph three\n    c1 --> c2\n    subgraph inner [Inside]\n      c2 --> c3\n    end\n  end\n  c1 --> a2\n  one --> two\n  three -- words --> two\n  x --> three\n  x --> a1 & c3\n  classDef hot fill:#f96,stroke:#333,stroke-width:3px\n  class a1,b2 hot\n  style c2 fill:#1b2a4a,color:#fff\n";

#[test]
fn flowcharts_are_drawn_with_every_shape_group_and_style() {
    check(
        "flow-shapes",
        &ask("mermaid", FLOW),
        &[
            "Start here",
            "Is it working?",
            "Yes",
            "No, not yet",
            "Look at the log",
            "Database",
            "End",
            "A flag",
            "Six",
            "again and again",
        ],
    );
    let svg = check(
        "flow-groups",
        &ask("mermaid", GROUPS),
        &[
            "First group",
            "Second group with a long title",
            "three",
            "Inside",
            "words",
        ],
    );
    assert!(!svg.contains("classDef"));
    let svg = String::from_utf8(export(&ask("mermaid", GROUPS), Kind::Svg).unwrap()).unwrap();
    assert!(svg.contains("#ff9966") && svg.contains("#1b2a4a"));
    // Scripts of many kinds, breaks, emphasis and long words.
    let far = "flowchart BT\n  a[\"বাংলা লেখা\"] --> b[\"漢字のラベルはとても長いので折り返されます、たぶん二行か三行になる\"]\n  b --> c[\"مرحبا بالعالم\"]\n  c --> d[\"`One **bold** word`\"]\n  d --> e[Averyveryveryveryveryverylongwordwithoutanybreakinitatallwhichgoesonandon<br/>second line]\n  e --> f@{ shape: cloud, label: \"In the cloud\" }\n  f --> g@{ shape: doc, label: \"Paper\" } --> h@{ shape: tri, label: \"Up\" }\n";
    let t = check(
        "flow-scripts",
        &ask("flowchart", far),
        &["One bold word", "second line", "In the cloud", "Paper"],
    );
    assert!(t.contains("漢字") || !has_font("漢字"), "{t}");
    // The same without its first line, with settings, in grey.
    check(
        "flow-grey",
        &ask(
            "flowchart",
            "%%{init: {'theme':'neutral'}}%%\nflowchart RL\nA --> B & C --> D\nA ~~~ D\nA <--> D",
        ),
        &["A", "D"],
    );
}
#[test]
fn flowcharts_have_rounded_cards_and_soft_labels() {
    let source = "flowchart TD\n  A[One] -->|yes| B[Two]\n";
    let svg = String::from_utf8(export(&ask("mermaid", source), Kind::Svg).unwrap()).unwrap();
    assert!(svg.contains("fill=\"#eef2ff\"") && svg.contains("stroke=\"#4f46e5\""));
    assert!(svg.contains("fill=\"#0f172a\"") && svg.contains("fill-opacity=\"0.05\""));
    assert!(svg.contains("fill=\"#f8fafc\"") && svg.contains("fill=\"#475569\""));
    let grey = String::from_utf8(
        export(
            &ask("mermaid", "%%{init: {'theme':'neutral'}}%%\nflowchart TD\n  A --> B"),
            Kind::Svg,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(!grey.contains("#eef2ff") && !grey.contains("fill-opacity"));
}

#[test]
fn mistakes_in_flowcharts_are_placed_and_nothing_is_followed() {
    assert_eq!(fails("mermaid", "flowchart TD\n  A[open --> B").0, 1);
    assert_eq!(
        fails("mermaid", "flowchart TD\n  A --> B\n  A -> B"),
        (
            2,
            4,
            "“-” is not expected here; a line looks like --> or --- or -.->".into()
        )
    );
    assert_eq!(fails("mermaid", "flowchart TD\nsubgraph x\nA").0, 1);
    assert_eq!(fails("mermaid", "flowchart TD\nA\nend").0, 2);
    assert_eq!(fails("mermaid", "flowchart SIDEWAYS\nA").0, 0);
    assert!(fails("mermaid", "blockdiagram\nA").2.contains("not supported"));
    assert!(fails("mermaid", "flowchart TD\nA@{ shape: spaceship }")
        .2
        .contains("spaceship"));
    assert!(fails("mermaid", "").2.contains("empty"));
    let many: String = (0..2000).map(|i| format!("a{i} --> b{i}\n")).collect();
    assert!(fails("mermaid", &format!("flowchart TD\n{many}")).2.contains("1500"));
    assert!(fails("mermaid", &"flowchart TD\nA --> B\n".repeat(20_000))
        .2
        .contains("256 KB"));
    let mut shelf = Shelf::default();
    let v = shelf.show(
        1,
        &ask(
            "mermaid",
            "flowchart TD\nA[fa:fa-car Go] --> B\nclick A \"https://a.example\" _blank\nclick B call run()",
        ),
    );
    let v = v.shown.unwrap();
    assert!(!v.svg.contains("a.example") && v.notes.len() == 3, "{:?}", v.notes);
}
#[test]
fn random_flowcharts_end_without_a_crash() {
    stir("mermaid", &[FLOW, GROUPS], 260);
}
#[test]
fn a_drawing_is_made_once_and_an_old_one_is_marked_and_never_exported() {
    let mut shelf = Shelf::default();
    let good = ask("mermaid", "flowchart TD\nA --> B");
    let first = shelf.show(7, &good);
    assert!(first.drawn && !first.stale && first.trouble.is_none());
    assert!(!shelf.show(7, &good).drawn && !shelf.show(8, &good).drawn);
    let bad = ask("mermaid", "flowchart TD\nA --> B[");
    let v = shelf.show(7, &bad);
    assert!(v.stale && v.shown.unwrap().svg == first.shown.unwrap().svg);
    assert_eq!(v.trouble.unwrap().line, 1);
    for k in [Kind::Svg, Kind::Pdf, Kind::Png(96.0)] {
        assert!(export(&bad, k).is_err());
    }
    // Another fence has no drawing of its own to fall back to.
    let v = shelf.show(9, &bad);
    assert!(!v.stale && v.shown.is_none() && !v.drawn);
    shelf.keep(&[8]);
    assert!(shelf.show(7, &bad).shown.is_none());
}

const SEQUENCE: &str = "sequenceDiagram\n  autonumber\n  actor A as Alice\n  participant B as Bob<br/>the builder\n  box lightblue Back room\n    participant S as Server\n    participant D@{ \"type\": \"database\" }\n  end\n  A->>+B: Hello Bob, how are you?\n  B-->>-A: Great!\n  Note right of A: A thinks<br/>about it\n  loop Every minute\n    A->>S: ping\n    alt is well\n      S-->>A: pong\n    else is ill\n      S-xA: nothing at all happens here for a long while\n    end\n  end\n  S->>+D: read\n  D->>D: look it up\n  D--)-S: rows\n  Note over B,S: Both know this\n  rect rgb(235, 250, 235)\n    B<<->>S: talk\n  end\n  create participant C as Carl\n  S->>C: Welcome\n  destroy C\n  C-xS: Bye\n";
#[test]
fn messages_stand_between_their_participants() {
    let t = check(
        "sequence",
        &ask("mermaid", SEQUENCE),
        &[
            "Alice",
            "the builder",
            "Hello Bob, how are you?",
            "Great!",
            "[Every minute]",
            "[is ill]",
            "look it up",
            "Both know this",
            "Carl",
            "Bye",
            "Back room",
        ],
    );
    assert!(t.contains("10 talk") || t.contains("9 talk"), "{t}");
    check(
        "sequence-small",
        &ask("sequence", "Anna->Ben: নমস্কার\nBen-->Anna: 你好"),
        &["Anna", "Ben", "你好"],
    );
    assert_eq!(
        fails("mermaid", "sequenceDiagram\nA->>B: x\nloop y\nA->>B: z"),
        (2, 0, "“end” is missing for what begins here".into())
    );
    assert_eq!(fails("mermaid", "sequenceDiagram\nA->>B: x\n  A says hello").0, 2);
    assert_eq!(fails("mermaid", "sequenceDiagram\nA->>").0, 1);
    assert_eq!(fails("mermaid", "sequenceDiagram\nelse x").0, 1);
    stir("mermaid", &[SEQUENCE], 200);
}

const CLASSES: &str = "classDiagram\n  direction TB\n  note \"From Duck till Zebra\"\n  Animal <|-- Duck\n  Animal <|-- Fish\n  Animal : +int age\n  Animal : +String gender\n  Animal: +isMammal() bool*\n  class Duck{\n    <<interface>>\n    +String beakColor\n    -swim()\n    +quack(loud) List~String~\n  }\n  class Fish[\"A fish\"]\n  Customer \"1\" --> \"0..*\" Ticket : buys\n  Shape *-- Point\n  Shape o-- Colour : has a\n  Student ..> School\n  Ship ..|> Duck : behaves like\n  namespace Places {\n    class School\n    class Shape\n  }\n  note for Fish \"can swim\"\n  class Box~T~\n  Box : T value$\n  style Fish fill:#dfd\n";
const ENTITIES: &str = "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  CUSTOMER {\n    string name\n    string custNumber PK \"never changes\"\n    int age FK, UK\n  }\n  ORDER ||--|{ LINE-ITEM : contains\n  ORDER {\n    int orderNumber PK\n  }\n  CUSTOMER }|..|{ DELIVERY-ADDRESS : uses\n  p[Person] |o--o| CUSTOMER : \"is maybe\"\n  LINE-ITEM only one to zero or more PRODUCT : names\n";
const STATES: &str = "stateDiagram-v2\n  [*] --> Still\n  Still --> [*]\n  Still --> Moving : a push\n  Moving --> Still\n  Moving --> Crash\n  Crash --> [*]\n  state \"A long description\" as Long\n  Still --> Long\n  Long : and a second line\n  Long : and a third\n  state Active {\n    [*] --> NumOff\n    NumOff --> NumOn : key\n    NumOn --> NumOff : key\n    --\n    [*] --> CapsOff\n    CapsOff --> CapsOn\n  }\n  Crash --> Active\n  state fork_1 <<fork>>\n  Active --> fork_1\n  fork_1 --> Left\n  fork_1 --> Right\n  state pick <<choice>>\n  Left --> pick\n  pick --> Good : if fine\n  pick --> Bad : if not\n  note right of Bad\n    More words\n    on two lines\n  end note\n";
#[test]
fn classes_entities_and_states_are_drawn() {
    check(
        "classes",
        &ask("mermaid", CLASSES),
        &[
            "Animal",
            "+int age",
            "+isMammal() bool",
            "«interface»",
            "+quack(loud) List<String>",
            "A fish",
            "0..*",
            "buys",
            "Places",
            "can swim",
            "Box<T>",
            "T value",
            "From Duck till Zebra",
        ],
    );
    check(
        "entities",
        &ask("mermaid", ENTITIES),
        &[
            "CUSTOMER",
            "places",
            "custNumber",
            "PK",
            "FK, UK",
            "never changes",
            "LINE-ITEM",
            "Person",
            "is maybe",
            "PRODUCT",
        ],
    );
    check(
        "states",
        &ask("mermaid", STATES),
        &[
            "Still",
            "a push",
            "A long description",
            "and a third",
            "Active",
            "NumOff",
            "CapsOn",
            "if fine",
            "More words",
        ],
    );
}
#[test]
fn mistakes_in_classes_entities_and_states_are_placed() {
    assert_eq!(fails("mermaid", "classDiagram\nclass A {\n+x").0, 2);
    assert_eq!(fails("mermaid", "classDiagram\nA <|-- B\nwhat is this").0, 2);
    assert_eq!(fails("mermaid", "erDiagram\nA ||--o{ B : x\nA |-- B : y").0, 2);
    assert_eq!(fails("mermaid", "erDiagram\nA {\n  int\n}").0, 2);
    assert_eq!(
        fails("mermaid", "erDiagram\nA {\n  int x XX\n}"),
        (2, 8, "“XX” is no key; keys are PK, FK and UK".into())
    );
    assert_eq!(fails("mermaid", "stateDiagram-v2\nA --> B\nstate C {\nD").0, 3);
    assert_eq!(fails("mermaid", "stateDiagram-v2\nstate X <<odd>>").0, 1);
    stir("mermaid", &[CLASSES, ENTITIES, STATES], 260);
}

const BARS: &str = r#"{
  "title": {"text": "Visitors", "subtitle": "each quarter"},
  "data": {"values": [
    {"q": "Q1", "place": "North", "n": 1200.5}, {"q": "Q2", "place": "North", "n": 1900},
    {"q": "Q1", "place": "South", "n": 800}, {"q": "Q2", "place": "South", "n": -300},
    {"q": "Q3", "place": "South", "n": "many"}, {"q": "Q3", "place": "North"}
  ]},
  "mark": "bar",
  "encoding": {
    "x": {"field": "q", "type": "ordinal", "title": "Quarter"},
    "xOffset": {"field": "place"},
    "y": {"field": "n", "type": "quantitative", "title": "Visitors (persons)"},
    "color": {"field": "place", "title": "Region"}
  }
}"#;
const STACKED: &str = r#"{
  "data": {"values": "day,kind,h\nMon,Work,7.5\nMon,Sleep,8\nTue,Work,6\nTue,Sleep,7.25\nTue,A < B & c,2"},
  "layer": [
    {"mark": "bar"},
    {"mark": {"type": "text", "color": "white"}, "encoding": {"text": {"field": "h", "format": ".1f"}, "x": {"field": "h", "aggregate": "sum", "stack": "zero"}}}
  ],
  "encoding": {
    "y": {"field": "day", "type": "nominal", "sort": null, "title": null},
    "x": {"field": "h", "aggregate": "sum", "title": "Hours"},
    "color": {"field": "kind", "legend": {"title": "Kind"}}
  }
}"#;
const LINES: &str = r#"{
  "data": {"values": [
    {"d": "2024-01-05", "t": 3.5, "s": "Oslo"}, {"d": "2024-02-11", "t": 4.5, "s": "Oslo"}, {"d": "2024-03-05", "t": null, "s": "Oslo"},
    {"d": "2024-04-05", "t": 9, "s": "Oslo"}, {"d": "2024-05-05", "t": 14, "s": "Oslo"},
    {"d": "2024-01-05", "t": 12, "s": "Rome"}, {"d": "2024-03-05", "t": 15.25, "s": "Rome"}, {"d": "2024-05-05", "t": 21, "s": "Rome"}
  ]},
  "layer": [
    {"mark": {"type": "line", "point": true}, "encoding": {"color": {"field": "s", "title": "Town"}}},
    {"mark": {"type": "rule", "strokeDash": [4, 4]}, "encoding": {"x": {"datum": "2024-03-20"}, "y": null}}
  ],
  "encoding": {"x": {"field": "d", "type": "temporal", "title": "Day"}, "y": {"field": "t", "type": "quantitative", "title": "Temperature (°C)"}}
}"#;
const AREA: &str = r##"{"data": {"url": "folder/sales.csv"}, "mark": "area", "encoding": {
  "x": {"field": "month", "type": "temporal", "timeUnit": "yearmonth", "title": "Month"},
  "y": {"field": "amount", "aggregate": "sum", "stack": "normalize", "title": "Share"},
  "color": {"field": "product", "scale": {"range": ["#336699", "#cc6633"]}}}}"##;
const DOTS: &str = r#"{"data": {"url": "cars.json", "format": {"property": "rows"}}, "mark": "point", "encoding": {
  "x": {"field": "weight", "type": "quantitative", "scale": {"zero": false}, "title": "Weight (kg)"},
  "y": {"field": "use", "type": "quantitative", "title": "Use (l)"},
  "size": {"field": "power", "type": "quantitative"}, "shape": {"field": "kind"}, "color": {"field": "kind"}}}"#;
const HEAT: &str = r#"{"title": "Busy hours", "data": {"values": [
  {"d": "Mon", "h": 9, "n": 5}, {"d": "Mon", "h": 10, "n": 15}, {"d": "Tue", "h": 9, "n": 25}, {"d": "Tue", "h": 10, "n": 2}, {"d": "Wed", "h": 9, "n": 11}]},
  "mark": "rect", "encoding": {"x": {"field": "h", "type": "ordinal", "title": "Hour"}, "y": {"field": "d", "type": "nominal", "sort": ["Mon", "Tue", "Wed"], "title": "Day"},
  "color": {"field": "n", "type": "quantitative", "title": "Calls"}}}"#;
const RING: &str = r#"{"title": "Parts", "data": {"values": [{"k": "One", "v": 50}, {"k": "Two", "v": 30}, {"k": "Three", "v": 19}, {"k": "Four", "v": 0.5}, {"k": "Five", "v": 0.5}]},
  "mark": {"type": "arc", "innerRadius": 60}, "encoding": {"theta": {"field": "v", "type": "quantitative"}, "color": {"field": "k", "sort": null, "title": "Part"}}}"#;
const HISTOGRAM: &str = r#"{"data": {"values": [1.2, 1.9, 2.2, 3.1, 3.3, 3.9, 4.4, 5.8, 9.9]}, "mark": "bar", "encoding": {
  "x": {"field": "data", "bin": {"step": 2}, "title": "Size"}, "y": {"aggregate": "count"}}}"#;
const LOG: &str = r#"{"data": {"values": [{"a": 1, "b": 3}, {"a": 2, "b": 900}, {"a": 3, "b": 54000}, {"a": 4, "b": 0}]}, "mark": "circle", "encoding": {
  "x": {"field": "a", "type": "quantitative"}, "y": {"field": "b", "type": "quantitative", "scale": {"type": "log"}}}}"#;

fn files() -> Vec<(String, Vec<u8>)> {
    vec![
        ("sales.csv".into(), b"month,product,amount\n2024-01-03,Tea,10\n2024-01-20,Tea,5\n2024-01-03,Coffee,15\n2024-02-01,Tea,30\n2024-02-01,Coffee,10\n2024-03-01,Tea,1\n2024-03-01,Coffee,3\n".to_vec()),
        ("cars.json".into(), br#"{"rows": [{"weight": 900, "use": 5.1, "power": 60, "kind": "small"}, {"weight": 1400, "use": 7.5, "power": 120, "kind": "large"}, {"weight": 1800, "use": 9.9, "power": 240, "kind": "large"}, {"weight": 1100, "use": 5.6, "power": 75, "kind": "small"}]}"#.to_vec()),
    ]
}
/// What the page shows of a chart: its table and notes.
fn shown(language: &str, source: &str) -> std::sync::Arc<ff_convert::markdown::figure::Shown> {
    let f = files();
    let a = Ask {
        files: &f,
        ..ask(language, source)
    };
    let v = Shelf::default().show(0, &a);
    assert!(v.trouble.is_none(), "{:?}", v.trouble);
    v.shown.unwrap()
}
#[test]
fn charts_show_their_data() {
    let f = files();
    let with = |s| Ask {
        files: &f,
        ..ask("vega-lite", s)
    };
    let t = check(
        "chart-bars",
        &with(BARS),
        &[
            "Visitors",
            "each quarter",
            "Quarter",
            "Visitors (persons)",
            "Region",
            "North",
            "South",
            "Q3",
            "2,000",
            "−500",
        ],
    );
    assert!(!t.contains("many"));
    check(
        "chart-stacked",
        &with(STACKED),
        &["Mon", "Tue", "Hours", "Kind", "A < B & c", "7.5", "7.3"],
    );
    check(
        "chart-lines",
        &with(LINES),
        &["Oslo", "Rome", "Town", "Temperature (°C)", "Feb 2024"],
    );
    check("chart-area", &with(AREA), &["Month", "Share", "100%", "Tea", "Coffee"]);
    check(
        "chart-dots",
        &with(DOTS),
        &["Weight (kg)", "Use (l)", "small", "large", "power", "240"],
    );
    check(
        "chart-heat",
        &with(HEAT),
        &["Busy hours", "Hour", "Day", "Calls", "25", "Wed"],
    );
    check(
        "chart-ring",
        &with(RING),
        &["Parts", "Part", "One", "50 %", "30 %", "0.5 %"],
    );
    check("chart-histogram", &with(HISTOGRAM), &["Size", "Number of rows"]);
    check("chart-log", &with(LOG), &["1", "10", "100,000"]);
}
#[test]
fn charts_keep_every_digit_and_name_what_is_missing() {
    let s = shown("chart", BARS);
    assert_eq!(s.table[0], ["Quarter", "Visitors (persons)", "Region"]);
    assert_eq!(s.table[1], ["Q1", "1200.5", "North"]);
    let n: Vec<_> = s.notes.iter().map(|n| (n.line, n.message.as_str())).collect();
    assert!(
        n.contains(&(5, "row 5: “n” is “many”, which is no number; it was left out")),
        "{n:?}"
    );
    assert!(n.contains(&(5, "row 6 has no value for “n”")), "{n:?}");
    let s = shown("chart", STACKED);
    assert!(
        s.table
            .contains(&vec!["Sleep".to_owned(), "7.25".to_owned(), "Tue".to_owned()])
            || s.table.iter().any(|r| r.contains(&"7.25".to_owned())),
        "{:?}",
        s.table
    );
    let s = shown("chart", AREA);
    assert!(
        s.table.contains(&vec!["Jan 2024".into(), "15".into(), "Tea".into()]),
        "{:?}",
        s.table
    );
    let s = shown("chart", HISTOGRAM);
    assert_eq!(
        s.table[1..],
        [["0–2", "2"], ["2–4", "4"], ["4–6", "2"], ["8–10", "1"]].map(|r| r.map(str::to_owned).to_vec())
    );
    assert!(s.svg.contains("<title>Size: 2–4\nNumber of rows: 4</title>"));
    assert!(shown("chart", LOG)
        .notes
        .iter()
        .any(|n| n.message.starts_with("1 values of zero")));
    // Marks stand where their numbers say: 0.1 + 0.2 is 0.3.
    let s = shown(
        "chart",
        r#"{"data":{"values":[{"a":"x","b":0.1},{"a":"x","b":0.2}]},"mark":"bar","encoding":{"x":{"field":"a"},"y":{"field":"b","aggregate":"sum"}}}"#,
    );
    assert_eq!(s.table[1], ["x", "0.3"]);
}
#[test]
fn mistakes_in_charts_are_placed() {
    let one = |e: &str| {
        format!("{{\n \"data\": {{\"values\": [{{\"a\": \"x\", \"b\": 1}}]}},\n \"mark\": \"bar\",\n \"encoding\": {{\n  {e}\n }}\n}}")
    };
    assert_eq!(fails("chart", "{\n \"a\": 1,\n}").0, 2);
    assert_eq!(fails("chart", "{\"mark\": \"bar\"}").2, "“data” is missing");
    let f = fails("chart", &one("\"x\": {\"field\": \"c\"}"));
    assert_eq!((f.0, f.2.as_str()), (4, "no row has a field “c”; there are: a, b"));
    assert_eq!(
        fails("chart", &one("\"x\": {\"field\": \"a\", \"type\": \"odd\"}")).0,
        4
    );
    assert_eq!(
        fails(
            "chart",
            &one("\"y\": {\"field\": \"b\", \"scale\": {\"type\": \"pow\"}}")
        )
        .0,
        4
    );
    assert_eq!(
        fails(
            "chart",
            "{\"data\": {\"url\": \"https://example.org/a.csv\"}, \"mark\": \"bar\"}"
        )
        .2,
        "addresses are not followed; choose the file from this computer instead"
    );
    assert_eq!(
        fails("chart", "{\"data\": {\"url\": \"a.csv\"}, \"mark\": \"bar\"}").2,
        "the file “a.csv” was not chosen for this document"
    );
    assert!(fails("chart", "{\"hconcat\": []}").2.contains("several charts"));
    assert!(fails("chart", "{\"data\":{\"values\":[1]},\"mark\":\"boxplot\"}")
        .2
        .contains("“boxplot” is not supported"));
    stir("chart", &[BARS, STACKED, LINES, HEAT, RING, HISTOGRAM, LOG], 500);
}

const PIE: &str = "pie showData\n  title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85.9\n  \"Rats\" : 15\n";
const XY: &str = "xychart-beta\n  title \"Sales <b>\"\n  x-axis [jan, feb, \"mar, apr\", may]\n  y-axis \"Revenue (€)\" 4000 --> 11000\n  bar \"Shop\" [5000, 6000, 7500, 8200]\n  line \"Web\" [5000, 6200, 7000, 10500.5]\n";
const QUADRANT: &str = "quadrantChart\n  title Reach and engagement\n  x-axis Low Reach --> High Reach\n  y-axis Low --> High\n  quadrant-1 We should expand\n  quadrant-2 Need to promote\n  quadrant-3 Re-evaluate\n  quadrant-4 May be improved\n  Campaign A: [0.3, 0.6]\n  Campaign B: [0.45, 0.23] radius: 12, color: #ff3300\n  Campaign C:::big: [0.57, 0.69]\n  Campaign D: [0.57, 0.68]\n  classDef big color: #109060, radius: 9\n";
const SANKEY: &str = "sankey-beta\n\nCoal,Power,30.5\nGas,Power,20\nGas,Heat,15\nPower,Homes,25\nPower,\"Loss, waste\",25.5\nHeat,Homes,14\nHeat,\"Loss, waste\",1\n";
#[test]
fn short_charts_are_drawn() {
    check(
        "pie",
        &ask("mermaid", PIE),
        &["Pets", "Dogs [386]", "79.3 %", "17.6 %", "3.1 %"],
    );
    check(
        "xy",
        &ask("mermaid", XY),
        &[
            "Sales",
            "jan",
            "mar, apr",
            "Revenue (€)",
            "Shop",
            "Web",
            "4,000",
            "10,000",
        ],
    );
    check(
        "xy-lying",
        &ask("mermaid", &XY.replacen("beta", "beta horizontal", 1)),
        &["jan", "Shop", "10,000"],
    );
    check(
        "quadrant",
        &ask("mermaid", QUADRANT),
        &[
            "Reach and engagement",
            "We should expand",
            "Low Reach",
            "Campaign A",
            "Campaign B",
            "Campaign C",
            "Campaign D",
        ],
    );
    check(
        "sankey",
        &ask("mermaid", SANKEY),
        &["Coal 30.5", "Power 50.5", "Gas 35", "Homes 39", "Loss, waste 26.5"],
    );
    assert_eq!(shown("mermaid", XY).table[3], ["mar, apr", "7500", "7000"]);
    assert_eq!(fails("mermaid", "pie\n \"a\" : x"), (1, 7, "“x” is no number".into()));
    assert_eq!(fails("mermaid", "pie\n \"a\" : -3").0, 1);
    assert_eq!(
        fails("mermaid", "xychart-beta\n bar [1, 2, z]"),
        (1, 12, "“z” is no number".into())
    );
    assert_eq!(fails("mermaid", "quadrantChart\n A: [0.3, 1.6]").0, 1);
    assert_eq!(fails("mermaid", "sankey-beta\na,b").0, 1);
    assert!(fails("mermaid", "sankey-beta\na,b,1\nb,a,1").2.contains("circle"));
    stir("mermaid", &[PIE, XY, QUADRANT, SANKEY], 400);
}

const MIND: &str = "mindmap\n  root((Paper<br/>work))\n    Origins\n      Long history\n      ::icon(fa fa-book)\n      Popularisation\n        British author\n    [Research]\n      On effectiveness and features of the whole thing with many words\n      (On creation)\n    )Tools(\n      {{Pen}}\n      ))Loud((\n    বাংলা\n      العربية\n";
const GANTT: &str = "gantt\n  title A plan\n  dateFormat YYYY-MM-DD\n  excludes weekends\n  section Design\n  Sketch it :done, des1, 2024-01-05, 2024-01-10\n  Draw it with all details :active, crit, des2, after des1, 5d\n  section Build\n  Build the first part : 12d\n  Shown to everybody :milestone, m1, after des2, 0d\n  Test : t1, 2024-01-20, 2w\n  section Release\n  Write : 2024-01-16, until t1\n";
const TIMELINE: &str = "timeline\n  title Networks\n  section Early\n  2002 : LinkedIn\n  2004 : Facebook : Google\n       : Another one with a rather long name\n  section Late\n  2005 : YouTube\n  2006 : Twitter\n  2010 : Pictures\n";
const JOURNEY: &str = "journey\n  title My working day\n  section Go to work\n    Make tea: 5: Me\n    Go upstairs: 3: Me\n    Do work: 1: Me, Cat\n  section Go home\n    Go downstairs: 5: Me\n    Sit down: 5: Me\n";
const GIT: &str = "gitGraph\n  commit id: \"first\"\n  commit\n  branch develop\n  checkout develop\n  commit id: \"feature\" tag: \"v0.1\"\n  commit type: HIGHLIGHT id: \"big\"\n  checkout main\n  commit type: REVERSE\n  merge develop id: \"joined\" tag: \"v1.0\"\n  branch fix\n  cherry-pick id: \"feature\"\n  commit\n";
const ARCHITECTURE: &str = "architecture-beta\n  group api(cloud)[API]\n  group store(database)[Storage] in api\n  service db(database)[Database] in store\n  service disk1(disk)[Disk one] in store\n  service server(server)[Server] in api\n  service net(internet)[Internet]\n  junction j in api\n  db:L -- R:server\n  disk1:T -- B:db\n  net:R --> L:server\n  server:B -- T:j\n";
#[test]
fn trees_plans_and_times_are_drawn() {
    check(
        "mind",
        &ask("mermaid", MIND),
        &[
            "Paper",
            "work",
            "Origins",
            "British author",
            "On creation",
            "Pen",
            "Loud",
        ],
    );
    check(
        "gantt",
        &ask("mermaid", GANTT),
        &[
            "A plan",
            "Design",
            "Sketch it",
            "Draw it with all details",
            "Shown to everybody",
            "Release",
        ],
    );
    check(
        "timeline",
        &ask("mermaid", TIMELINE),
        &["Networks", "Early", "2004", "Google", "Pictures"],
    );
    check(
        "journey",
        &ask("mermaid", JOURNEY),
        &["My working day", "Go to work", "Make tea", "Cat"],
    );
    check(
        "git",
        &ask("mermaid", GIT),
        &[
            "main",
            "develop",
            "first",
            "feature",
            "v0.1",
            "joined",
            "cherry-pick:feature",
        ],
    );
    check(
        "git-down",
        &ask("mermaid", &GIT.replacen("gitGraph", "gitGraph TB:", 1)),
        &["main", "v1.0"],
    );
    check(
        "architecture",
        &ask("mermaid", ARCHITECTURE),
        &["API", "Storage", "Database", "Disk one", "Server", "Internet"],
    );
    let tangled =
        "architecture-beta\n service a[A]\n service b[B]\n service c[C]\n a:R -- L:b\n b:R -- L:c\n c:R -- L:a\n";
    check("architecture-ranks", &ask("mermaid", tangled), &["A", "B", "C"]);
    assert!(shown("mermaid", tangled).notes[0].message.contains("placed in ranks"));
    // Five days that begin on a Wednesday end on the next Wednesday, because the weekend is free.
    let t = shown("mermaid", GANTT);
    assert_eq!(
        t.table[2],
        [
            "Design",
            "Draw it with all details",
            "2024-01-10",
            "2024-01-17",
            "active, critical"
        ]
    );
}
#[test]
fn mistakes_in_trees_plans_and_times_are_placed() {
    assert_eq!(fails("mermaid", "mindmap\n  a\n  b").0, 2);
    assert_eq!(fails("mermaid", "mindmap\n  a\n    [b").0, 2);
    assert_eq!(
        fails("mermaid", "gantt\n A : 2024-13-01, 2d"),
        (1, 5, "“2024-13-01” is no day in the pattern YYYY-MM-DD".into())
    );
    assert_eq!(fails("mermaid", "gantt\n A : 2024-01-01, 2d\n B : after x, 2d").0, 2);
    assert_eq!(fails("mermaid", "timeline\n : lost").0, 1);
    assert_eq!(
        fails("mermaid", "journey\n Tea: 9: Me"),
        (1, 6, "“9” is no score from 0 to 5".into())
    );
    assert_eq!(fails("mermaid", "gitGraph\n checkout x").0, 1);
    assert_eq!(fails("mermaid", "gitGraph\n commit\n merge main").0, 2);
    assert_eq!(fails("mermaid", "architecture-beta\n service a[A]\n a:R -- L:b").0, 2);
    stir("mermaid", &[MIND, GANTT, TIMELINE, JOURNEY, GIT, ARCHITECTURE], 420);
}

const DOT: &str = "/* a graph */\nstrict digraph \"G\" {\n  rankdir=LR; label=\"How it works\"\n  node [shape=box, style=\"rounded,filled\", fillcolor=lightyellow]\n  edge [color=\"#884400\"]\n  // first part\n  subgraph cluster_a { label=\"Inside\"; style=filled; color=lightgrey; a -> b -> c [label=\"go\\non\"] }\n  start [shape=Mdiamond label=\"Start\"]\n  start -> a; start -> x\n  c -> {end1 end2} [style=dashed, arrowhead=odiamond]\n  x [shape=record, style=\"\", label=\"<f0> left|{top|low}|<f2> right\"]\n  x:f2 -> end1 [dir=both, headlabel=\"1\", taillabel=\"n\"]\n  h [shape=plaintext label=<<table><tr><td><b>Bold</b></td><td>cell</td></tr></table>>]\n  { rank=same; end1; end2; h }\n  c -> a [constraint=true penwidth=2]\n  \"বাংলা নাম\" -> end2 [lhead=nothing URL=\"http://example.org\"]\n}\n";
#[test]
fn graphs_are_drawn_in_ranks() {
    check(
        "dot",
        &ask("dot", DOT),
        &[
            "How it works",
            "Inside",
            "go",
            "Start",
            "left",
            "top",
            "low",
            "right",
            "Bold",
            "cell",
        ],
    );
    let n: Vec<_> = shown("graphviz", DOT).notes.iter().map(|n| n.message.clone()).collect();
    assert!(n.contains(&"links of a diagram are not followed".to_owned()), "{n:?}");
    check(
        "dot-plain",
        &ask("dot", "graph { a -- b -- c -- a; d }"),
        &["a", "b", "c", "d"],
    );
    assert_eq!(
        fails("dot", "digraph {\n a -- b\n}"),
        (1, 3, "in a digraph lines are written as ->".into())
    );
    assert_eq!(
        fails("dot", "digraph {\n a -> b [label=\"x\n}"),
        (1, 15, "a quotation mark is missing".into())
    );
    assert_eq!(fails("dot", "digraph {\n a -> \n}").0, 2);
    assert_eq!(fails("dot", "digraph { a").2, "“}” is missing");
    assert!(fails("dot", &format!("digraph {{ {} }}", "{".repeat(5000)))
        .2
        .contains("40 times"));
    stir("dot", &[DOT], 200);
}

const UML_TALK: &str = "@startuml\n' a comment\n!theme plain\ntitle Signing in\nactor User as U\nparticipant \"Web page\" as W #lightblue\nbox \"Servers\" #eeeeee\n  database Store as D <<sql>>\n  queue Jobs\nend box\nautonumber 10 5\nU -> W ++ : opens **the** page\nW -[#red]>> D ++ : asks\nnote right of D\n  Two lines\n  of words\nend note\nreturn row\nalt found\n  W --> U : shows\nelse not found\n  W ->x U : fails\nend\n== Later ==\n...5 minutes...\ncreate Mail\nW -> Mail ** : sends\nMail -> Mail : waits\nW -> Mail !! : ends\n[-> W : outside\nW --> U -- : bye\nref over U, W : see page 2\n@enduml\n";
const UML_CLASSES: &str = "@startuml\nskinparam classAttributeIconSize 0\nabstract class Shape {\n  +name: String\n  {static} count: int\n  {abstract} area(): double\n}\ninterface Drawable <<drawn>>\nclass Circle extends Shape implements Drawable {\n  -r: double\n  --\n  +area(): double\n}\nenum Colour {\n  RED\n  GREEN\n}\npackage \"Data\" #f0f0f0 {\n  class \"List<T>\" as List\n  class Map<K, V>\n}\nShape \"1\" *-- \"0..n\" List : holds >\nCircle ..> Colour : uses\nCircle : +grow(by: double)\nMap <.. List\nobject box1 {\n  a = 1\n}\nnote left of Shape : The base\n@enduml\n";
const UML_USES: &str = "@startuml\nleft to right direction\nactor Guest as g\n:Cook at home: as c\nrectangle Restaurant {\n  usecase \"Eat food\" as UC1\n  (Pay for\\nthe food) as UC2 #lightyellow\n  (Cook)\n}\ng --> UC1\ng --> UC2 : by card\nc --> (Cook)\nUC2 ..> UC1 : <<include>>\nnote right of (Cook) : Only at noon\n@enduml\n";
const UML_PARTS: &str = "@startuml\npackage \"Front\" {\n  [Web page] as web\n  interface \"HTTP\" as api\n}\nnode Server {\n  component Shop [\n  Shop\n  of all things\n  ]\n  database \"Rows\" as db\n  queue Jobs\n}\ncloud Net\nartifact file.war\nweb -down- api\napi --> Shop : asks\nShop -[#blue,dashed]-> db\nShop -right-> Jobs\nJobs ..> Net\nfile.war --> Server\nfolder F\nF -[hidden]-> Net\n@enduml\n";
const UML_STEPS: &str = "@startuml\nstart\n:Open the file;\n#lightyellow:Read\nall of it;\nif (is it ok?) then (yes)\n  :Go on|\nelseif (can it be mended?) then (maybe)\n  :Mend it;\n  note right: Rare\nelse (no)\n  :Say so;\n  stop\nendif\nwhile (more pages?) is (yes)\n  :Show page;\nendwhile (no)\n-> done with it;\npartition \"In parallel\" {\n  fork\n    :Print;\n  fork again\n    :Save;\n  end fork\n}\nrepeat\n  :Try;\n  if (broken?) then (yes)\n    break\n  endif\nrepeat while (again?) is (yes) not (no)\nswitch (kind)\ncase ( a )\n  :A;\ncase ( b )\n  :B;\nendswitch\nstop\n@enduml\n";
const UML_STATES: &str = "@startuml\n[*] --> Idle\nstate \"Working hard\" as W {\n  [*] -> One\n  One --> Two : next\n}\nstate Fork <<fork>>\nIdle -down-> W : start\nW --> [*]\nIdle : waits\nstate Done #lightgreen\nW -[#red]-> Done\nnote right of Idle : quiet\n@enduml\n";
#[test]
fn plantuml_diagrams_are_drawn() {
    check(
        "uml-talk",
        &ask("plantuml", UML_TALK),
        &[
            "Signing in",
            "Web page",
            "Servers",
            "10",
            "15",
            "asks",
            "Two lines",
            "row",
            "not found",
            "Later",
            "5 minutes",
            "sends",
            "outside",
            "see page 2",
        ],
    );
    check(
        "uml-classes",
        &ask("puml", UML_CLASSES),
        &[
            "Shape",
            "+name: String",
            "area(): double",
            "«drawn»",
            "Circle",
            "RED",
            "Data",
            "List<T>",
            "Map<K, V>",
            "0..n",
            "holds",
            "uses",
            "+grow(by: double)",
            "a = 1",
            "The base",
        ],
    );
    check(
        "uml-uses",
        &ask("plantuml", UML_USES),
        &[
            "Guest",
            "Cook at home",
            "Restaurant",
            "Eat food",
            "the food",
            "by card",
            "include",
            "Only at noon",
        ],
    );
    check(
        "uml-parts",
        &ask("plantuml", UML_PARTS),
        &[
            "Front",
            "Web page",
            "HTTP",
            "Server",
            "of all things",
            "Rows",
            "Jobs",
            "Net",
            "file.war",
            "asks",
        ],
    );
    check(
        "uml-steps",
        &ask("plantuml", UML_STEPS),
        &[
            "Open the file",
            "all of it",
            "is it ok?",
            "maybe",
            "Rare",
            "Say so",
            "more pages?",
            "done with it",
            "In parallel",
            "Save",
            "again?",
            "kind",
        ],
    );
    check(
        "uml-states",
        &ask("uml", UML_STATES),
        &["Idle", "Working hard", "One", "next", "start", "waits", "Done", "quiet"],
    );
    let f = |t: &str| fails("plantuml", t);
    assert_eq!(
        (
            f("A -> B\n  !include http://example.org/x").0,
            f("A -> B\n  !include x").1
        ),
        (1, 2)
    );
    assert!(f("@startsalt\n{\n}\n@endsalt").2.contains("@startuml is"));
    assert_eq!(
        f("start\n:a;\nif (x) then (y)\n:b;"),
        (2, 0, "what begins here has no end".into())
    );
    assert_eq!(f("start\n|Lane|\n:a;").0, 1);
    assert_eq!(f("(*) --> \"a\"").0, 0);
    assert_eq!(f("A -> B\nend").0, 1);
    assert_eq!(f("class A {\n x\n").0, 0);
    assert_eq!(f("node N {\n [A]\n").0, 0);
    assert_eq!(f("[A] --> [B]\nthis is nothing").0, 1);
    assert!(f(&format!("node N\n{}", "node X {\n".repeat(400)))
        .2
        .contains("30 times"));
    let all = [UML_TALK, UML_CLASSES, UML_USES, UML_PARTS, UML_STEPS, UML_STATES];
    stir("plantuml", &all, 400);
}

/// Made-up islands: a square land with a lake, a triangle, and one without a number.
const LAND: &str = r#"{"type":"FeatureCollection","features":[
 {"type":"Feature","id":"N","properties":{"name":"Northland","fill":"red"},"geometry":{"type":"Polygon","coordinates":[[[0,40],[20,40],[20,55],[0,55],[0,40]],[[8,48],[8,52],[13,52],[13,48],[8,48]]]}},
 {"type":"Feature","id":"S","properties":{"name":"Southland"},"geometry":{"type":"MultiPolygon","coordinates":[[[[0,28],[20,28],[20,40],[0,40],[0,28]]],[[[24,30],[27,30],[25,34],[24,30]]]]}},
 {"type":"Feature","id":"E","properties":{"name":"পূর্ব দেশ"},"geometry":{"type":"Polygon","coordinates":[[[20,40],[38,44],[20,55],[20,40]]]}},
 {"type":"Feature","id":"X","properties":{"name":"Nowhere"},"geometry":{"type":"Polygon","coordinates":[[[20,95],[38,44],[20,55],[20,95]]]}}
]}"#;
const SHADED: &str = r#"{
 "title": "People by region",
 "projection": "mercator",
 "grid": true,
 "regions": {
  "data": "land.geojson",
  "value": "people", "legend": "People (thousands)", "steps": 4, "scheme": "greens", "format": ",.0f",
  "key": "code",
  "rows": {"values": [{"code":"N","people":1200},{"code":"S","people":5400},{"code":"Q","people":1}]}
 },
 "points": {
  "data": {"url": "towns.csv"}, "longitude": "lon", "latitude": "lat", "label": "town", "size": "ships"
 },
 "attribution": "Outlines: own drawing"
}"#;
const TOWNS: &str = "town,lon,lat,ships\nHarbour,2,41,900\nHill,17,50,100\nLost,17,950,10\nBad,x,5,1\n";
const TOPO: &str = r#"{"type":"Topology","transform":{"scale":[1,1],"translate":[0,0]},
 "map":{"regions":{"object":"lands","color":"side","label":"side"},"projection":"equal-earth","title":"Two sides"},
 "arcs":[[[10,0],[0,20]],[[10,20],[-10,0],[0,-20],[10,0]],[[10,20],[10,0],[0,-20],[-10,0]]],
 "objects":{"lands":{"type":"GeometryCollection","geometries":[
  {"type":"Polygon","arcs":[[0,1]],"properties":{"side":"West"}},
  {"type":"Polygon","arcs":[[-1,-3]],"properties":{"side":"East"}}]},"line":{"type":"LineString","arcs":[0]}}}"#;
const PLACES: &str = r##"{"type":"FeatureCollection","features":[
 {"type":"Feature","properties":{"name":"Start","marker-color":"#1a7f37","marker-size":"large"},"geometry":{"type":"Point","coordinates":[178,-17]}},
 {"type":"Feature","properties":{"name":"Route","stroke":"#aa3300","stroke-width":3},"geometry":{"type":"LineString","coordinates":[[178,-17],[-178,-15],[-172,-13.5]]}},
 {"type":"Feature","properties":{"title":"End"},"geometry":{"type":"Point","coordinates":[-172,-13.5]}}],
 "map":{"bounds":[175,-20,-170,-10],"grid":true}}"##;
#[test]
fn maps_show_shapes_and_rows() {
    let files = [
        ("land.geojson".to_owned(), LAND.as_bytes().to_vec()),
        ("towns.csv".to_owned(), TOWNS.as_bytes().to_vec()),
    ];
    let with = |s| Ask {
        files: &files,
        ..ask("map", s)
    };
    check(
        "map-shaded",
        &with(SHADED),
        &[
            "People by region",
            "Northland",
            "Southland",
            "Harbour",
            "Hill",
            "People (thousands)",
            "No data",
            "1,200 – 2,250",
            "4,350 – 5,400",
            "own drawing",
        ],
    );
    let v = Shelf::default().show(0, &with(SHADED)).shown.unwrap();
    let notes: Vec<_> = v.notes.iter().map(|n| n.message.as_str()).collect();
    for n in [
        "“land.geojson”, feature 4 “Nowhere”: position 1: the latitude 95 is not between −90 and 90; the longitude comes first; it was left out",
        "row 3: no region is called “Q”",
        "no number in “people” for পূর্ব দেশ",
        "row 3: the latitude 950 is not between −90 and 90; it was left out",
        "row 4: “x” in “lon” is no number; it was left out",
    ] {
        assert!(notes.contains(&n), "{n}\n{notes:#?}");
    }
    assert_eq!(v.table[0], ["Name", "Kind", "people", "ships", "Longitude", "Latitude"]);
    assert_eq!(v.table[2], ["Southland", "Area", "5400", "", "", ""]);
    assert_eq!(v.table[4], ["Harbour", "Point", "", "900", "2", "41"]);
    assert!(
        v.alt.contains("people from 1,200 to 5,400") && v.alt.contains("2 markers"),
        "{}",
        v.alt
    );

    check("map-plain", &ask("geojson", LAND), &["Northland", "Southland"]);
    check("map-topo", &ask("topojson", TOPO), &["Two sides", "West", "East"]);
    check("map-line", &ask("geojson", PLACES), &["Start", "End", "Route"]);
    let base = r#"{"base":{"data":"land.geojson","attribution":"Own drawing"},"points":{"data":{"values":[{"longitude":5,"latitude":45,"n":"A","kind":"x"},{"longitude":25,"latitude":47,"n":"B","kind":"y"}]},"label":"n","color":"kind"}}"#;
    check("map-base", &with(base), &["A", "B", "kind", "Own drawing"]);
}
#[test]
fn a_lake_stays_open_on_a_map() {
    // The lake lies at 10.5 and 50 degrees; the land around it is red.
    let png = export(&ask("geojson", LAND), Kind::Png(72.0)).unwrap();
    let p = image::load_from_memory(&png).unwrap().to_rgb8();
    let red = |x: f64, y: f64| {
        let c = p
            .get_pixel((x * p.width() as f64) as u32, (y * p.height() as f64) as u32)
            .0;
        c[0] > 200 && c[1] < 60
    };
    // Shares of the picture: 0 to 38 degrees east and 28 to 55 north, with a small edge.
    let at = |lon: f64, lat: f64| ((lon + 0.76) / 39.52, 1.0 - (lat - 27.46) / 28.08);
    let (lake, land) = (at(10.5, 50.0), at(4.0, 50.0));
    assert!(red(land.0, land.1) && !red(lake.0, lake.1));
}
#[test]
fn wrong_maps_say_where() {
    assert_eq!(
        fails("map", "{\n \"regions\": {\"data\": \"http://example.org/a.json\"}\n}").0,
        1
    );
    assert!(fails("map", "{\"base\": \"land.geojson\"}").2.contains("attribution"));
    assert!(fails("map", "{\"regions\": {\"data\": \"land.geojson\"}}")
        .2
        .contains("was not chosen"));
    let t = fails(
        "map",
        "{\n\"projection\": \"globe\",\n\"points\":{\"data\":{\"values\":[{\"longitude\":1,\"latitude\":2}]}}}",
    );
    assert_eq!((t.0, t.1), (1, 0));
    assert!(fails(
        "map",
        "{\"points\":{\"data\":{\"values\":[{\"longitude\":1,\"latitude\":200}]}}}"
    )
    .2
    .contains("valid place"));
    assert!(fails("geojson", "{\"type\":\"Nothing\"}").2.contains("no shape"));
    assert!(fails("geojson", "[1]").2.contains("“type” is missing"));
    assert!(fails("geojson", "{\"type\":").2.contains("JSON"));
    let deep = format!(
        "{}{{\"type\":\"Point\",\"coordinates\":[1,2]}}{}",
        "{\"type\":\"GeometryCollection\",\"geometries\":[".repeat(30),
        "]}".repeat(30)
    );
    fails("geojson", &deep);
    stir("geojson", &[LAND, PLACES], 200);
    stir("topojson", &[TOPO], 200);
    let own = SHADED.replace("\"land.geojson\"", LAND).replace(
        "{\"url\": \"towns.csv\"}",
        "{\"values\":[{\"lon\":3,\"lat\":41,\"ships\":4,\"town\":\"T\"}]}",
    );
    stir("map", &[&own], 300);
}

/// The largest sources that are still drawn, and the first ones that are refused.
#[test]
fn large_sources_end_in_time() {
    let mut dice = 7usize;
    let mut next = |n: usize| {
        dice = dice
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (dice >> 33) % n
    };
    let lines = |arrow: &str, n: usize, m: usize, next: &mut dyn FnMut(usize) -> usize| -> String {
        (0..m).map(|_| format!("n{} {arrow} n{}\n", next(n), next(n))).collect()
    };
    let dense = lines("-->", 1400, 2900, &mut next);
    let many = lines("-->", 1400, 3100, &mut next);
    let steps: String = (0..1300).map(|i| format!(":step {i};\n")).collect();
    let nested = format!("start\n{}{}", "if (a) then (b)\n:x;\n".repeat(55), "endif\n".repeat(55));
    let talk: String = (0..3900)
        .map(|i| format!("a{} -> a{} : m{i}\n", i % 190, (i * 7) % 190))
        .collect();
    let rows: String = (0..19_000).map(|i| format!("{i},{}\\n", (i * 37) % 1000)).collect();
    let chart = format!("{{\"data\":{{\"values\":\"x,y\\n{rows}\"}},\"mark\":\"point\",\"encoding\":{{\"x\":{{\"field\":\"x\",\"type\":\"quantitative\"}},\"y\":{{\"field\":\"y\",\"type\":\"quantitative\"}}}}}}");
    let ring: Vec<String> = (0..200_000)
        .map(|i| {
            let a = i as f64 / 200_000.0 * std::f64::consts::TAU;
            format!("[{},{}]", 40.0 * a.cos() + (a * 900.0).sin(), 40.0 * a.sin())
        })
        .collect();
    let map = format!("{{\"type\":\"Polygon\",\"coordinates\":[[{}]]}}", ring.join(","));
    let near: String = (0..1200)
        .map(|i| format!("n{i} --> n{}\nn{i} --> n{}\n", i + 1 + next(6), i + 1 + next(3)))
        .collect();
    let all = [
        ("mermaid", format!("flowchart TD\n{near}")),
        ("mermaid", format!("flowchart TD\n{dense}")),
        ("mermaid", format!("flowchart TD\n{many}")),
        ("mermaid", format!("stateDiagram-v2\n{dense}")),
        ("mermaid", format!("classDiagram\n{dense}")),
        ("mermaid", format!("mindmap\n root\n{}", "  leaf\n".repeat(1400))),
        ("dot", format!("digraph {{ {} }}", lines("->", 1400, 2900, &mut next))),
        (
            "dot",
            format!(
                "digraph {{ {{{}}} -> {{{}}} }}",
                "a b c d ".repeat(20),
                (0..900).map(|i| format!("z{i} ")).collect::<String>()
            ),
        ),
        ("plantuml", format!("start\n{steps}stop")),
        ("plantuml", nested),
        ("plantuml", talk),
        ("plantuml", format!("[a]\n{}", lines("-->", 1400, 2900, &mut next))),
        ("vega-lite", chart),
        ("geojson", map),
        ("geojson", "[".repeat(200_000)),
        ("dot", "digraph{".repeat(20_000)),
        ("plantuml", "(".repeat(200_000)),
        ("plantuml", format!("a {} b", "-".repeat(200_000))),
        ("mermaid", format!("flowchart TD\n{}", "a-->".repeat(50_000))),
    ];
    for (i, (language, source)) in all.iter().enumerate() {
        let start = std::time::Instant::now();
        let done = export(&ask(language, source), Kind::Svg);
        let took = start.elapsed().as_secs_f64();
        println!(
            "{i} {language}: {took:.1} s, {:?}",
            done.as_ref().map(Vec::len).map_err(|t| &t.message)
        );
        // Without optimising; far more than it takes, so that only a hang fails.
        assert!(took < 60.0, "{i} {language}: {took}");
    }
}

/// Files that the examples name.
fn chosen() -> Vec<(String, Vec<u8>)> {
    vec![
        ("data.csv".to_owned(), b"name,amount\nOne,3\nTwo,5\n".to_vec()),
        (
            "places.csv".to_owned(),
            b"name,longitude,latitude\nHere,5,45\n".to_vec(),
        ),
        (
            "outline.geojson".to_owned(),
            LAND.replace("[20,95]", "[20,57]").into_bytes(),
        ),
    ]
}
#[test]
fn every_template_draws_without_a_warning() {
    let files = chosen();
    let mut names = std::collections::HashSet::new();
    for t in ff_convert::markdown::templates::all() {
        assert!(names.insert(t.name.clone()), "{}", t.name);
        let a = Ask {
            files: &files,
            ..ask(&t.language, &t.source)
        };
        check(&format!("template {}", t.name), &a, &[]);
        let v: ff_core::MdDrawing = Shelf::default().show(0, &a).into();
        assert_eq!((v.notes, v.trouble, v.stale), (vec![], None, false), "{}", t.name);
        assert!(!v.alt.is_empty() && v.svg.starts_with("<svg"), "{}", t.name);
        if matches!(t.group.as_str(), "Charts" | "Maps") {
            assert!(v.table.len() > 1, "{}", t.name);
        }
    }
}
/// Every example in the documentation is drawn; those under “broken” must fail.
#[test]
fn every_example_of_the_documentation_is_drawn() {
    let text = include_str!("../../../docs/diagrams.md");
    let files = chosen();
    let (mut fence, mut count): (Option<(&str, String)>, usize) = (None, 0);
    for l in text.lines() {
        match &mut fence {
            None => {
                fence = l
                    .strip_prefix("```")
                    .filter(|l| !l.is_empty())
                    .map(|l| (l, String::new()))
            }
            Some((info, source)) if l == "```" => {
                let language = info.split_whitespace().next().unwrap_or("");
                let a = Ask {
                    info,
                    files: &files,
                    ..ask(language, source)
                };
                if ff_convert::markdown::registry::family(language).is_some() {
                    let r = export(&a, Kind::Svg);
                    assert!(r.is_ok(), "{source}\n{:?}", r.err());
                    count += 1;
                }
                fence = None;
            }
            Some((_, source)) => {
                source.push_str(l);
                source.push('\n');
            }
        }
    }
    assert!(count >= 25, "{count}");
}

#[test]
fn a_source_tells_which_files_it_wants() {
    let chart = r#"{"data":{"url":"a.csv"},"layer":[{"data":{"url":"b/c d.json"}},{"data":{"url":"a.csv"}}]}"#;
    assert_eq!(figure::files("vega-lite", chart), ["a.csv", "b/c d.json"]);
    let map = r#"{"base":{"data":"land.json"},"data":"parts.geojson","rows":{"url":"n.csv"},"label":"x"}"#;
    let mut all = figure::files("map", map);
    all.sort();
    assert_eq!(all, ["land.json", "n.csv", "parts.geojson"]);
    assert!(figure::files("mermaid", chart).is_empty() && figure::files("chart", "{").is_empty());
    assert!(figure::known("Mermaid") && !figure::known("d2") && !figure::known("text"));
}

#[test]
fn members_on_the_line_of_the_bracket_are_not_lost() {
    let src = "classDiagram\n class Duck{ +String beak\n +swim()\n }\n class Swan{ +int neck; +fly() }";
    check(
        "members",
        &ask("mermaid", src),
        &["Duck", "+String beak", "+swim()", "+int neck", "+fly()"],
    );
    let src = "erDiagram\n CUSTOMER { string name PK \"the name\" int age date born FK, UK }\n ORDER { int number PK\n string town }";
    check(
        "fields",
        &ask("mermaid", src),
        &[
            "string", "name", "the name", "int", "age", "date", "born", "FK, UK", "number", "town",
        ],
    );
    for bad in ["int age XX", "int"] {
        let src = format!("erDiagram\n A {{ {bad} }}");
        assert!(export(&ask("mermaid", &src), Kind::Svg).is_err(), "{bad}");
    }
}
