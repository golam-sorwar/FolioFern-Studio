//! Reconciliation through the actual command line and worker.
use std::process::{Command, Output};

fn data(left: &str, right: &str, args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let files = [("left.csv", left), ("right.csv", right)];
    for (name, value) in files {
        std::fs::write(dir.path().join(name), value).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
        .current_dir(dir.path())
        .args(["data", "left.csv", "right.csv", "--key", "id"])
        .args(args)
        .output()
        .unwrap();
    for (name, value) in files {
        assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), value.as_bytes());
    }
    output
}

#[test]
fn ambiguous_dates_need_an_order_and_opposite_orders_resolve_independently() {
    let l = "id,day\n007,03/04/2026\n9007199254740993,25/04/2026\n";
    let r = "id,day\n007,03/04/2026\n9007199254740993,04/25/2026\n";
    let uncertain = data(l, r, &["--date", "day"]);
    let note = String::from_utf8_lossy(&uncertain.stderr);
    assert_eq!(uncertain.status.code(), Some(1), "{note}");
    assert!(
        note.contains("--left-dates") && note.contains("--right-dates"),
        "{note}"
    );
    assert!(String::from_utf8_lossy(&uncertain.stdout).contains("matched=0"));
    for (left, right, order, other, delta) in [(l, r, "dmy", "mdy", "-30d"), (r, l, "mdy", "dmy", "30d")] {
        let o = data(
            left,
            right,
            &["--date", "day", "--left-dates", order, "--right-dates", other, "--json"],
        );
        assert_eq!(o.status.code(), Some(1), "{}", String::from_utf8_lossy(&o.stderr));
        let report: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(report["entries"][0]["diffs"][0]["delta"], delta);
        assert_eq!(report["entries"][1]["status"], "matched");
        assert_eq!(report["entries"][1]["keyValues"][0], "9007199254740993");
        assert_eq!(report["warnings"], serde_json::json!([]));
    }
}

#[test]
fn omitted_currency_is_named_and_can_be_checked() {
    let l = "id,amt,currency\n1,100,USD\n";
    let r = "id,amt,currency\n1,100,EUR\n";
    let o = data(l, r, &["--amount", "amt", "--json"]);
    let note = String::from_utf8_lossy(&o.stderr);
    assert!(note.contains("Not compared") && note.contains("currency"), "{note}");
    let report: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(report["warnings"][0]["code"], "uncompared_columns");
    let checked = data(l, r, &["--amount", "amt", "--currency-column", "currency"]);
    assert_eq!(checked.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&checked.stdout).contains("changed=1"));
}
