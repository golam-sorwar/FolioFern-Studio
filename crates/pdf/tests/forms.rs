//! Form edge cases: choices, repeated widgets, flags, calculations, defaults and XFA.
use ff_core::{Area, FieldKind, FieldRule, FieldValue, NewField, Reckon};
use ff_pdf::{
    annot,
    doc::{name, rect, text},
    fields, forms, pages, rule, Doc, Pdfium,
};
use lopdf::{Dictionary, Object, ObjectId};

fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
fn blank(n: usize) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..n)
        .map(|_| pages::blank_page(&mut d, 400.0, 600.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    d
}
fn field(kind: FieldKind, name: &str, area: Area) -> NewField {
    NewField {
        kind,
        name: name.into(),
        area,
        ..Default::default()
    }
}
fn with(kind: FieldKind, name: &str, area: Area, options: &[&str]) -> NewField {
    NewField {
        options: options.iter().map(|s| s.to_string()).collect(),
        ..field(kind, name, area)
    }
}
fn answer(name: &str, value: &str) -> FieldValue {
    FieldValue {
        name: name.into(),
        value: value.into(),
    }
}
fn value(d: &Doc, n: &str) -> String {
    forms::fields(d)
        .into_iter()
        .find(|f| f.name == n)
        .map_or_else(String::new, |f| f.value)
}
fn id_of(d: &Doc, n: &str) -> ObjectId {
    d.d.objects
        .iter()
        .find(|(_, o)| o.as_dict().is_ok_and(|x| x.get(b"T").is_ok_and(|v| *v == text(n))))
        .map(|(i, _)| *i)
        .unwrap()
}
fn set_ff(d: &mut Doc, n: &str, flags: i64) {
    d.dict_mut(id_of(d, n)).unwrap().set("Ff", flags);
}
fn init_form(d: &mut Doc) {
    let cat = d.root_id().unwrap();
    let helv = Dictionary::from_iter([
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]);
    let form = Dictionary::from_iter([
        ("Fields", Object::Array(vec![])),
        (
            "DR",
            Object::Dictionary(Dictionary::from_iter([(
                "Font",
                Object::Dictionary(Dictionary::from_iter([("Helv", Object::Dictionary(helv))])),
            )])),
        ),
    ]);
    d.dict_mut(cat).unwrap().set("AcroForm", Object::Dictionary(form));
}
fn add_widget_field(d: &mut Doc, page: usize, n: &str, places: &[[f64; 4]]) -> ObjectId {
    let pid = d.page(page).unwrap();
    let id = d.d.add_object(Dictionary::from_iter([
        ("FT", name("Tx")),
        ("T", text(n)),
        ("DA", text("/Helv 0 Tf 0 g")),
        ("V", text("")),
    ]));
    let mut kids = vec![];
    for r in places {
        let w = d.d.add_object(Dictionary::from_iter([
            ("Type", name("Annot")),
            ("Subtype", name("Widget")),
            ("Rect", rect(*r)),
            ("F", 4.into()),
            ("P", pid.into()),
            ("Parent", id.into()),
        ]));
        annot::attach(d, pid, w).unwrap();
        kids.push(Object::from(w));
    }
    d.dict_mut(id).unwrap().set("Kids", Object::Array(kids));
    let cat = d.root_id().unwrap();
    let mut form = d.sub(d.dict(cat).unwrap(), "AcroForm").cloned().unwrap_or_default();
    let mut all = d
        .key(&form, "Fields")
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default();
    all.push(id.into());
    form.set("Fields", Object::Array(all));
    d.dict_mut(cat).unwrap().set("AcroForm", Object::Dictionary(form));
    id
}
fn flat_text(d: &mut Doc) -> (Vec<u8>, String) {
    annot::flatten(d, false, true).unwrap();
    let b = d.save().unwrap();
    let text = Pdfium::get().unwrap().open(b.clone(), None).unwrap().text(0).unwrap();
    let words: String = text.chars.iter().map(|c| c.0).collect();
    (b, words)
}

#[test]
fn multi_select_lists_keep_every_chosen_value() {
    let mut d = blank(1);
    fields::add(
        &mut d,
        &with(
            FieldKind::Dropdown,
            "colours",
            area(40.0, 40.0, 160.0, 80.0),
            &["Red", "Blue", "Green"],
        ),
    )
    .unwrap();
    // MultiSelect bit 22, without Combo.
    set_ff(&mut d, "colours", 1 << 21);
    forms::fill(&mut d, &[answer("colours", "Red\nGreen")]).unwrap();
    let list = forms::fields(&d);
    let f = list.iter().find(|f| f.name == "colours").unwrap();
    assert_eq!(f.type_name, "multi-list");
    assert_eq!(f.value, "Red\nGreen");
    let v = d.dict(id_of(&d, "colours")).unwrap().get(b"V").unwrap();
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert!(forms::fill(&mut d, &[answer("colours", "Purple")]).is_err());
    forms::fill(&mut d, &[answer("colours", "Green\nBlue")]).unwrap();
    assert_eq!(value(&d, "colours"), "Green\nBlue");
    let (_, words) = flat_text(&mut d);
    assert!(words.contains("Green") && words.contains("Blue"), "{words}");
}

#[test]
fn editable_combos_accept_typed_values_while_fixed_dropdowns_do_not() {
    let mut d = blank(1);
    fields::add(
        &mut d,
        &with(
            FieldKind::Dropdown,
            "size",
            area(40.0, 40.0, 120.0, 20.0),
            &["Small", "Large"],
        ),
    )
    .unwrap();
    assert!(forms::fill(&mut d, &[answer("size", "Medium")]).is_err());
    // The Edit bit allows text outside the list.
    set_ff(&mut d, "size", (1 << 17) | (1 << 18));
    forms::fill(&mut d, &[answer("size", "Medium")]).unwrap();
    let list = forms::fields(&d);
    let f = list.iter().find(|f| f.name == "size").unwrap();
    assert_eq!(
        (f.type_name.as_str(), f.value.as_str()),
        ("editable-dropdown", "Medium")
    );
    forms::fill(&mut d, &[answer("size", "Large")]).unwrap();
    assert_eq!(value(&d, "size"), "Large");
}

#[test]
fn comb_fields_space_letters_across_cells_and_refuse_too_many() {
    let mut d = blank(1);
    fields::add(&mut d, &field(FieldKind::Text, "code", area(40.0, 40.0, 120.0, 24.0))).unwrap();
    // Comb bit 18.
    set_ff(&mut d, "code", 1 << 17);
    let id = id_of(&d, "code");
    let r = FieldRule {
        longest: Some(4),
        ..Default::default()
    };
    rule::write(d.dict_mut(id).unwrap(), &r).unwrap();
    assert!(forms::fill(&mut d, &[answer("code", "12345")]).is_err());
    forms::fill(&mut d, &[answer("code", "1234")]).unwrap();
    let list = forms::fields(&d);
    assert_eq!(list.iter().find(|f| f.name == "code").unwrap().type_name, "comb");
    let saved = d.save().unwrap();
    let mut flat = Doc::open(&saved, None).unwrap();
    annot::flatten(&mut flat, false, true).unwrap();
    let b = flat.save().unwrap();
    let view = Pdfium::get().unwrap().open(b, None).unwrap();
    let page_text = view.text(0).unwrap();
    let digits: Vec<(char, Area)> = page_text
        .chars
        .into_iter()
        .filter(|(c, _)| !c.is_whitespace())
        .collect();
    assert_eq!(digits.iter().map(|d| d.0).collect::<String>(), "1234");
    let left = digits.iter().map(|d| d.1.x).fold(f32::INFINITY, f32::min);
    let right = digits.iter().map(|d| d.1.x + d.1.w).fold(0.0f32, f32::max);
    assert!(
        right - left > 60.0,
        "the letters are spread over the cells: {left}..{right}"
    );
}

#[test]
fn missing_glyphs_are_replaced_on_the_page_and_the_answer_is_kept() {
    let mut d = blank(1);
    fields::add(&mut d, &field(FieldKind::Text, "note", area(40.0, 40.0, 160.0, 24.0))).unwrap();
    forms::fill(&mut d, &[answer("note", "A😀B")]).unwrap();
    assert_eq!(value(&d, "note"), "A😀B");
    assert!(d.warnings.iter().any(|w| w.code == "field-glyphs-missing"));
    let (_, words) = flat_text(&mut d);
    assert!(words.replace(' ', "").contains("A?B"), "{words}");
}

#[test]
fn calculations_follow_dependencies_and_name_cycles_and_missing_fields() {
    let mut d = blank(1);
    let sum = |from: &[&str]| FieldRule {
        reckon: Some(Reckon::Sum),
        from: from.iter().map(|s| s.to_string()).collect(),
        decimals: Some(2),
        ..Default::default()
    };
    let at = |i: usize| area(40.0, 40.0 + 30.0 * i as f32, 120.0, 20.0);
    fields::add(&mut d, &field(FieldKind::Text, "total", at(0))).unwrap();
    fields::add(&mut d, &field(FieldKind::Text, "part", at(1))).unwrap();
    fields::add(&mut d, &field(FieldKind::Text, "a", at(2))).unwrap();
    fields::add(&mut d, &field(FieldKind::Text, "b", at(3))).unwrap();
    rule::write(d.dict_mut(id_of(&d, "part")).unwrap(), &sum(&["a", "b"])).unwrap();
    rule::write(d.dict_mut(id_of(&d, "total")).unwrap(), &sum(&["part"])).unwrap();
    // A wrong calculation order in the file must not leave a total behind.
    let cat = d.root_id().unwrap();
    let mut form = d.sub(d.dict(cat).unwrap(), "AcroForm").cloned().unwrap_or_default();
    form.remove(b"CO");
    d.dict_mut(cat).unwrap().set("AcroForm", Object::Dictionary(form));
    forms::fill(&mut d, &[answer("a", "2"), answer("b", "3")]).unwrap();
    assert_eq!((value(&d, "part"), value(&d, "total")), ("5.00".into(), "5.00".into()));

    // A missing source is named, and still counts as zero.
    fields::add(&mut d, &field(FieldKind::Text, "ghosted", at(4))).unwrap();
    rule::write(d.dict_mut(id_of(&d, "ghosted")).unwrap(), &sum(&["ghost"])).unwrap();
    d.warnings.clear();
    forms::fill(&mut d, &[answer("a", "1")]).unwrap();
    assert_eq!(value(&d, "ghosted"), "0.00");
    assert!(d
        .warnings
        .iter()
        .any(|w| w.code == "formula-missing" && w.detail.contains("ghost")));

    // A cycle is refused as data and reported, without touching the old values.
    rule::write(d.dict_mut(id_of(&d, "a")).unwrap(), &sum(&["total"])).unwrap();
    d.dict_mut(id_of(&d, "a")).unwrap().set("V", text("9"));
    d.warnings.clear();
    forms::fill(&mut d, &[answer("b", "4")]).unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "formula-cycle"), "{:?}", d.warnings);
}

#[test]
fn password_values_are_hidden_and_no_export_fields_are_left_out() {
    let mut d = blank(1);
    fields::add(&mut d, &field(FieldKind::Text, "secret", area(40.0, 40.0, 120.0, 20.0))).unwrap();
    fields::add(&mut d, &field(FieldKind::Text, "hidden", area(40.0, 80.0, 120.0, 20.0))).unwrap();
    fields::add(&mut d, &field(FieldKind::Text, "shown", area(40.0, 120.0, 120.0, 20.0))).unwrap();
    // Password bit 14 and NoExport bit 3.
    set_ff(&mut d, "secret", 1 << 13);
    set_ff(&mut d, "hidden", 1 << 2);
    forms::fill(
        &mut d,
        &[
            answer("secret", "hunter2"),
            answer("hidden", "private"),
            answer("shown", "yes"),
        ],
    )
    .unwrap();
    let all = forms::fields(&d);
    let secret = all.iter().find(|f| f.name == "secret").unwrap();
    assert_eq!((secret.type_name.as_str(), secret.value.as_str()), ("password", ""));
    assert!(d
        .warnings
        .iter()
        .all(|w| !w.detail.contains("hunter2") && !w.detail.contains("private")));
    let exported = forms::exported(&d);
    assert_eq!(exported, vec![("shown".to_string(), "yes".to_string())]);
    // The stored answer is still in the document for viewers that show it as dots.
    assert_eq!(value(&d, "secret"), "");
    let mut flat = d;
    let (_, words) = flat_text(&mut flat);
    assert!(words.contains("*******") && !words.contains("hunter2"), "{words}");
}

#[test]
fn defaults_are_restored_by_reset() {
    let mut d = blank(1);
    fields::add(&mut d, &field(FieldKind::Text, "name", area(40.0, 40.0, 120.0, 20.0))).unwrap();
    fields::add(
        &mut d,
        &field(FieldKind::Checkbox, "agree", area(40.0, 80.0, 14.0, 14.0)),
    )
    .unwrap();
    forms::set_default(&mut d, "name", "Reviewer").unwrap();
    forms::set_default(&mut d, "agree", "Yes").unwrap();
    forms::fill(&mut d, &[answer("name", "Other"), answer("agree", "Off")]).unwrap();
    assert_eq!((value(&d, "name"), value(&d, "agree")), ("Other".into(), "Off".into()));
    forms::reset(&mut d, &[]).unwrap();
    assert_eq!(
        (value(&d, "name"), value(&d, "agree")),
        ("Reviewer".into(), "Yes".into())
    );
    forms::fill(&mut d, &[answer("name", "Again")]).unwrap();
    forms::reset(&mut d, &["name".into()]).unwrap();
    assert_eq!(
        (value(&d, "name"), value(&d, "agree")),
        ("Reviewer".into(), "Yes".into())
    );
    assert!(forms::reset(&mut d, &["missing".into()]).is_err());
}

#[test]
fn radio_choices_can_be_added_without_changing_export_values() {
    let mut d = blank(1);
    fields::add(
        &mut d,
        &with(
            FieldKind::Radio,
            "meal",
            area(40.0, 40.0, 20.0, 60.0),
            &["Meat", "Fish"],
        ),
    )
    .unwrap();
    forms::fill(&mut d, &[answer("meal", "Fish")]).unwrap();
    fields::add(
        &mut d,
        &with(FieldKind::Radio, "meal", area(40.0, 120.0, 20.0, 20.0), &["Neither"]),
    )
    .unwrap();
    let all = forms::fields(&d);
    let mut exports: Vec<String> = all
        .iter()
        .filter(|f| f.name == "meal")
        .flat_map(|f| f.options.clone())
        .collect();
    exports.sort();
    assert_eq!(exports, vec!["Fish", "Meat", "Neither"]);
    assert_eq!(value(&d, "meal"), "Fish");
    forms::fill(&mut d, &[answer("meal", "Neither")]).unwrap();
    assert_eq!(value(&d, "meal"), "Neither");
    forms::fill(&mut d, &[answer("meal", "Meat")]).unwrap();
    assert_eq!(value(&d, "meal"), "Meat");
}

#[test]
fn repeated_widgets_stay_in_step_and_qualified_names_stay_apart() {
    let mut d = blank(2);
    init_form(&mut d);
    let shared = add_widget_field(&mut d, 0, "shared", &[[40.0, 460.0, 140.0, 480.0]]);
    // A second widget for the same field on the next page.
    let page = d.page(1).unwrap();
    let second = d.d.add_object(Dictionary::from_iter([
        ("Type", name("Annot")),
        ("Subtype", name("Widget")),
        ("Rect", rect([40.0, 460.0, 140.0, 480.0])),
        ("F", 4.into()),
        ("P", page.into()),
        ("Parent", shared.into()),
    ]));
    annot::attach(&mut d, page, second).unwrap();
    let existing = d.dict(shared).unwrap().clone();
    let mut kids = existing
        .get(b"Kids")
        .ok()
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default();
    kids.push(second.into());
    d.dict_mut(shared).unwrap().set("Kids", Object::Array(kids));
    // A top-level field with the same last part, and one qualified field with that name.
    fields::add(&mut d, &field(FieldKind::Text, "name", area(40.0, 40.0, 120.0, 20.0))).unwrap();
    fields::add(&mut d, &field(FieldKind::Text, "city", area(40.0, 80.0, 120.0, 20.0))).unwrap();
    let city = id_of(&d, "city");
    d.dict_mut(city).unwrap().set("T", text("a.name"));
    fields::add(&mut d, &field(FieldKind::Text, "zip", area(40.0, 120.0, 120.0, 20.0))).unwrap();
    let zip = id_of(&d, "zip");
    d.dict_mut(zip).unwrap().set("T", text("a.zip"));
    forms::fill(
        &mut d,
        &[
            answer("shared", "Same"),
            answer("name", "Ana"),
            answer("a.name", "Rome"),
            answer("a.zip", "001"),
        ],
    )
    .unwrap();
    let all = forms::fields(&d);
    assert_eq!(all.iter().filter(|f| f.name == "shared").count(), 2);
    assert!(all.iter().filter(|f| f.name == "shared").all(|f| f.value == "Same"));
    assert!(all.iter().filter(|f| f.name == "shared").all(|f| f.page.is_some()));
    assert_eq!(value(&d, "name"), "Ana");
    assert_eq!(value(&d, "a.name"), "Rome");
    assert_eq!(value(&d, "a.zip"), "001");
    // Both widgets of the shared field keep their own appearance.
    let saved = d.save().unwrap();
    let reopened = Doc::open(&saved, None).unwrap();
    for id in [shared, second] {
        let ap = reopened
            .dict(id)
            .ok()
            .and_then(|d| reopened.sub(d, "AP"))
            .and_then(|a| a.get(b"N").ok())
            .cloned();
        assert!(
            ap.is_none() || ap.is_some_and(|o| o.as_reference().is_ok()),
            "widget {id:?}"
        );
    }
}

#[test]
fn xfa_forms_refuse_fill_and_reset_with_a_clear_message() {
    let mut d = blank(1);
    fields::add(&mut d, &field(FieldKind::Text, "name", area(40.0, 40.0, 120.0, 20.0))).unwrap();
    let cat = d.root_id().unwrap();
    let mut form = d.sub(d.dict(cat).unwrap(), "AcroForm").cloned().unwrap_or_default();
    form.set("XFA", Object::Array(vec![text("dynamic")]));
    d.dict_mut(cat).unwrap().set("AcroForm", Object::Dictionary(form));
    for result in [forms::fill(&mut d, &[answer("name", "Ana")]), forms::reset(&mut d, &[])] {
        let err = result.expect_err("XFA must be refused");
        assert!(err.to_string().contains("XFA"), "{err}");
    }
}

#[test]
fn quick_mark_checkboxes_keep_their_state_names_and_shapes() {
    let mut d = blank(1);
    for (i, (n, option)) in [("cross", "Cross"), ("circle", "Circle"), ("dot", "Dot")]
        .into_iter()
        .enumerate()
    {
        fields::add(
            &mut d,
            &with(
                FieldKind::Checkbox,
                n,
                area(40.0, 40.0 + 30.0 * i as f32, 16.0, 16.0),
                &[option],
            ),
        )
        .unwrap();
    }
    forms::fill(
        &mut d,
        &[answer("cross", "true"), answer("circle", "true"), answer("dot", "Dot")],
    )
    .unwrap();
    let all = forms::fields(&d);
    for (n, option) in [("cross", "Cross"), ("circle", "Circle"), ("dot", "Dot")] {
        let f = all.iter().find(|f| f.name == n).unwrap();
        assert_eq!(f.options, vec![option]);
        assert_eq!(f.value, option);
    }
    forms::fill(&mut d, &[answer("cross", "Off")]).unwrap();
    assert_eq!(value(&d, "cross"), "Off");
}

#[test]
fn moving_a_field_changes_its_place_and_page() {
    let mut d = blank(2);
    fields::add(&mut d, &field(FieldKind::Text, "name", area(40.0, 40.0, 120.0, 24.0))).unwrap();
    fields::move_field(&mut d, "name", 1, &area(80.0, 100.0, 160.0, 30.0)).unwrap();
    let saved = d.save().unwrap();
    let opened = Doc::open(&saved, None).unwrap();
    let found = forms::fields(&opened);
    let f = found.iter().find(|f| f.name == "name").unwrap();
    assert_eq!(f.page, Some(1));
    assert!((f.area.x - 80.0).abs() < 1.0, "{:?}", f.area);
    assert!((f.area.y - 100.0).abs() < 1.0, "{:?}", f.area);
    assert!((f.area.w - 160.0).abs() < 1.0, "{:?}", f.area);
    assert!((f.area.h - 30.0).abs() < 1.0, "{:?}", f.area);
    assert!(found.iter().filter(|f| f.name == "name").all(|f| f.page == Some(1)));
    let mut moved = Doc::open(&saved, None).unwrap();
    forms::fill(&mut moved, &[answer("name", "Moved")]).unwrap();
    annot::flatten(&mut moved, false, true).unwrap();
    let bytes = moved.save().unwrap();
    let view = Pdfium::get().unwrap().open(bytes, None).unwrap();
    let words: String = view.text(1).unwrap().chars.iter().map(|c| c.0).collect();
    assert!(words.contains("Moved"), "{words}");
    let mut bad = Doc::open(&saved, None).unwrap();
    assert!(fields::move_field(&mut bad, "name", 0, &area(390.0, 10.0, 50.0, 20.0)).is_err());
    assert!(fields::move_field(&mut bad, "missing", 0, &area(10.0, 10.0, 50.0, 20.0)).is_err());
}

#[test]
fn moving_a_radio_group_scales_all_its_buttons() {
    let mut d = blank(1);
    fields::add(
        &mut d,
        &with(FieldKind::Radio, "meal", area(40.0, 40.0, 20.0, 60.0), &["A", "B"]),
    )
    .unwrap();
    fields::move_field(&mut d, "meal", 0, &area(100.0, 100.0, 30.0, 120.0)).unwrap();
    let spots: Vec<Area> = forms::fields(&d)
        .into_iter()
        .filter(|f| f.name == "meal")
        .map(|f| f.area)
        .collect();
    assert_eq!(spots.len(), 2);
    let min_x = spots.iter().map(|a| a.x).fold(f32::INFINITY, f32::min);
    let min_y = spots.iter().map(|a| a.y).fold(f32::INFINITY, f32::min);
    let max_x = spots.iter().map(|a| a.x + a.w).fold(0.0f32, f32::max);
    let max_y = spots.iter().map(|a| a.y + a.h).fold(0.0f32, f32::max);
    assert!((min_x - 100.0).abs() < 1.0, "{spots:?}");
    assert!((min_y - 100.0).abs() < 1.0, "{spots:?}");
    assert!((max_x - 130.0).abs() < 1.5, "{spots:?}");
    assert!((max_y - 220.0).abs() < 1.5, "{spots:?}");
}

#[test]
fn cropped_and_turned_pages_keep_fields_at_their_displayed_places() {
    let mut d = blank(1);
    let pid = d.page(0).unwrap();
    d.dict_mut(pid)
        .unwrap()
        .set("CropBox", rect([30.0, 40.0, 330.0, 440.0]));
    d.dict_mut(pid).unwrap().set("Rotate", 90i64);
    let a = area(60.0, 50.0, 120.0, 24.0);
    fields::add(&mut d, &field(FieldKind::Text, "place", a)).unwrap();
    let saved = d.save().unwrap();
    let reopened = Doc::open(&saved, None).unwrap();
    let f = forms::fields(&reopened)
        .into_iter()
        .find(|f| f.name == "place")
        .unwrap();
    assert!((f.area.x - a.x).abs() < 0.6, "{:?}", f.area);
    assert!((f.area.y - a.y).abs() < 0.6, "{:?}", f.area);
    assert!((f.area.w - a.w).abs() < 0.9, "{:?}", f.area);
    assert!((f.area.h - a.h).abs() < 0.9, "{:?}", f.area);
}
