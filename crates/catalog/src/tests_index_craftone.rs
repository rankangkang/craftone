use super::*;

const PHOTOS: u64 = 8;

fn library() -> Catalog {
    let mut c = Catalog::new();
    for i in 0..PHOTOS {
        let p = Photo::new(PhotoId(i + 1), Source::Demo { scene: 1 }, &format!("p{i}.jpg"), "JPEG", 60, 40, "2026-01-01T00:00:00");
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    c
}

#[test]
fn library_sort_flags_follow_edits_and_preserve_natural_ties() {
    let mut c = library();
    let (first, last) = (PhotoId(1), PhotoId(PHOTOS));
    c.apply(Op::SetFlag { id: first, flag: Flag::Reject }).unwrap();
    c.apply(Op::SetFlag { id: last, flag: Flag::Pick }).unwrap();
    let filter = Filter::default();
    let mut sort = Sort { key: SortKey::Flag, ascending: false, ..Default::default() };
    let ids = c.query(&filter, &sort);
    assert_eq!(ids.first(), Some(&last));
    assert_eq!(ids.last(), Some(&first));
    c.apply(Op::SetFlag { id: first, flag: Flag::Pick }).unwrap();
    let updated = c.follow(&ids, &[first], &filter, &sort, None);
    assert_eq!(updated, c.query(&filter, &sort));
    assert_eq!(&updated[..2], &[last, first]);
    sort.ascending = true;
    assert_eq!(c.query(&filter, &sort), updated.into_iter().rev().collect::<Vec<_>>());
}

#[test]
fn library_sort_labels_use_palette_order_and_leave_unlabeled_photos_together() {
    let mut c = library();
    let (red, blue, none) = (PhotoId(7), PhotoId(2), PhotoId(5));
    c.apply(Op::SetLabel { id: blue, label: Some(ColorLabel::Blue) }).unwrap();
    c.apply(Op::SetLabel { id: red, label: Some(ColorLabel::Red) }).unwrap();
    let sort = Sort { key: SortKey::ColorLabel, ascending: true, ..Default::default() };
    let ids = c.query(&Filter::default(), &sort);
    let at = |id| ids.iter().position(|&x| x == id).unwrap();
    assert!(at(none) < at(red) && at(red) < at(blue));
    let op = Op::SetLabelName { label: ColorLabel::Blue, name: Some("A".into()) };
    c.apply(op).unwrap();
    assert_eq!(ids, c.query(&Filter::default(), &sort));
}

#[test]
fn library_sort_extensions_ignore_case_and_use_the_last_suffix() {
    let mut c = Catalog::new();
    for (i, name) in ["z.jpg", "a.RAW", "x", "b.edit.JPG", "y.DnG"].iter().enumerate() {
        let p = Photo::new(PhotoId(1 + i as u64), Source::Demo { scene: 1 }, name, "Image", 10, 9, "2026-01-01");
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    let sort = Sort { key: SortKey::Extension, ascending: true, ..Default::default() };
    let ids = c.query(&Filter::default(), &sort);
    let names = ids.iter().map(|id| c.photo(*id).unwrap().file_name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["x", "y.DnG", "b.edit.JPG", "z.jpg", "a.RAW"]);
}

#[test]
fn library_sort_modification_dates_exclude_catalog_edits_and_keep_unknown_dates_last() {
    let mut c = library();
    let a = PhotoId(1);
    let b = PhotoId(2);
    for (id, when) in [(a, "2026-01-02T12:00:00"), (b, "2025-10-01T12:00:00")] {
        c.apply(Op::SetFileModified { id, modified: Some(when.into()) }).unwrap();
    }
    let mut sort = Sort { key: SortKey::FileModified, ascending: true, ..Default::default() };
    let run = |sort: &Sort| c.query(&Filter::default(), sort);
    assert_eq!(&run(&sort)[..2], &[b, a]);
    sort.ascending = false;
    assert_eq!(&run(&sort)[..2], &[a, b]);
    assert_ne!(c.date_group(a, sort.key, GroupBy::Month), c.date_group(b, sort.key, GroupBy::Month));
}

#[test]
fn library_sort_aspect_ratios_use_upright_originals_and_exact_fractions() {
    let mut c = Catalog::new();
    for (id, w, h) in [(1, 300, 200), (2, 2, 3), (3, 0, 0), (4, 3, 2), (5, u32::MAX, u32::MAX - 1), (6, u32::MAX, u32::MAX)] {
        let p = Photo::new(PhotoId(id), Source::Demo { scene: 1 }, &format!("p{id}.jpg"), "JPEG", w, h, "2026-01-01");
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    let mut sort = Sort { key: SortKey::AspectRatio, ascending: true, ..Default::default() };
    let ordered = |sort: &Sort| c.query(&Filter::default(), sort).iter().map(|id| id.0).collect::<Vec<_>>();
    assert_eq!(ordered(&sort), [2, 6, 5, 1, 4, 3]);
    sort.ascending = false;
    assert_eq!(ordered(&sort), [4, 1, 5, 6, 2, 3]);
}

#[test]
fn virtual_copy_names_are_searchable_in_plain_and_fielded_queries() {
    let mut c = library();
    let original = PhotoId(1);
    let id = c.alloc_photo_id();
    let mut p = (**c.photo(original).unwrap()).clone();
    p.id = id;
    p.copy_of = Some(original);
    p.copy_name = Some("Été proof 预览".into());
    let search = |c: &Catalog, text: &str| c.query(&Filter { text: text.into(), ..Default::default() }, &Sort::default());
    assert!(search(&c, "预览").is_empty());
    let inverse = c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    for q in ["ÉTÉ proof", "预览", r#"copyname:"été proof""#, "copy:true 预览"] {
        assert_eq!(search(&c, q), [id]);
    }
    assert!(search(&c, "file:预览").is_empty());
    c.apply(inverse).unwrap();
    assert!(search(&c, "预览").is_empty());
}
