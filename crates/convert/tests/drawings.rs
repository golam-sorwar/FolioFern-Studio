//! Diagrams, charts and maps. With QH_KEEP set, what is made is left in that folder to be looked at.
use ff_convert::markdown::figure::{export, Ask, Kind, Shelf};
use ff_pdf::Pdfium;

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
    for x in words {
        assert!(plain.contains(x), "{name}: “{x}” is missing in {plain}");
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
    assert!(t.contains("漢字"), "{t}");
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
