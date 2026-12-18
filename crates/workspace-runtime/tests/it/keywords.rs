//! Behavioral coverage for the Keywording box's catalog-independent calculations, keyword-set
//! display and registered command mapping.
use lightcraft_engine::{
    Session,
    catalog::{Catalog, Op, Photo, PhotoId, Source},
};
use lightcraft_workspace_api::keywords::{
    self as api, Change, Chip, Entered, GAP, LINES, OFFERS, Offers, Owner, RECENT, chip_edges, chip_label, grouped, lines, measured, path_lines,
    rows_of, suggestion_names,
};
use lightcraft_workspace_runtime::keywords::{
    self, chips, commands, distinct, entered, entered_text, keyword_sets, offers, owner, owner_matches, selection_matches, suggestions, typed_before,
    typed_names, typing, will_export, with_containing,
};
use serde_json::json;

fn library(keywords: &[&[&str]]) -> (Catalog, Vec<PhotoId>) {
    let mut c = Catalog::new();
    let mut ids = Vec::new();
    for k in keywords {
        let id = c.alloc_photo_id();
        let mut p = Photo::new(id, Source::Demo { scene: 1 }, "a.jpg", "JPEG", 3, 2, "2026-01-01");
        p.meta.keywords = k.iter().map(|s| s.to_string()).collect();
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        ids.push(id);
    }
    (c, ids)
}

fn shown(chips: &[Chip]) -> Vec<(&str, usize, usize)> {
    chips.iter().map(|c| (c.path.as_str(), c.have, c.of)).collect()
}

/// The chips are the keywords of every selected photo, by name, each saying how many of the
/// selected photos have it.
#[test]
fn the_chips_are_the_selections_keywords() {
    let (c, ids) = library(&[&["travel|Italy", "beach"], &["beach", "Weddings"], &["sea"]]);
    assert_eq!(shown(&chips(&c, &ids[..2])), [("beach", 2, 2), ("travel|Italy", 1, 2), ("Weddings", 1, 2)]);
    assert!(chips(&c, &ids[..2])[0].on_all() && !chips(&c, &ids[..2])[1].on_all());
    assert_eq!(shown(&chips(&c, &ids[2..])), [("sea", 1, 1)]);
    assert!(chips(&c, &[]).is_empty());
}

/// A keyword two photos spell differently is one chip, spelled as the library spells it.
#[test]
fn a_keyword_spelled_two_ways_is_one_chip() {
    let (c, ids) = library(&[&["Beach"], &["beach"], &["BEACH", "beach"]]);
    assert_eq!(shown(&chips(&c, &ids)), [("Beach", 3, 3)]);
}

/// "Will Export": the names exported files carry for the selection, as the keyword tag options
/// say (a keyword left out goes, its parents and synonyms come), each with how many of the
/// selected photos carry it.
#[test]
fn will_export_shows_what_exported_files_carry() {
    use lightcraft_engine::catalog::keywords::KeywordInfo;
    let (mut c, ids) = library(&[&["Places|Lisbon", "draft"], &["Places|Lisbon"]]);
    let out = KeywordInfo { include_on_export: false, ..KeywordInfo::default() };
    c.apply(Op::SetKeyword { path: "Places".into(), info: Some(out.clone()) }).unwrap();
    c.apply(Op::SetKeyword { path: "draft".into(), info: Some(out) }).unwrap();
    c.apply(Op::SetKeyword { path: "Places|Lisbon".into(), info: Some(KeywordInfo { synonyms: vec!["Lisboa".into()], ..KeywordInfo::default() }) })
        .unwrap();
    assert_eq!(shown(&will_export(&c, &ids)), [("Lisboa", 2, 2), ("Lisbon", 2, 2)]);
    assert!(will_export(&c, &[]).is_empty());
}

/// A chip too long for its row is cut from the front: the keyword's own name and the asterisk
/// of a partial one stay.
#[test]
fn a_long_chip_keeps_its_name_and_asterisk() {
    let chars = |s: &str| s.chars().count() as f32;
    assert_eq!(chip_label("travel|Lisbon", false, 40.0, chars), "travel › Lisbon");
    assert_eq!(chip_label("travel|Lisbon", true, 40.0, chars), "travel › Lisbon *");
    let cut = chip_label("Places|Portugal|Lisbon|Belém tower", true, 24.0, chars);
    assert_eq!(cut, "…Lisbon › Belém tower *");
    assert!(chars(&cut) <= 24.0);
    assert!(chip_label("Places|Lisbon", false, 4.0, chars).starts_with('…'), "even with hardly any room");
}

/// A keyword the Keyword List has is spelled as it spells it.
#[test]
fn a_listed_keyword_is_spelled_as_listed() {
    use lightcraft_engine::catalog::keywords::KeywordInfo;
    let (mut c, ids) = library(&[&["beach"]]);
    c.apply(Op::SetKeyword { path: "Beach".into(), info: Some(KeywordInfo::default()) }).unwrap();
    assert_eq!(shown(&chips(&c, &ids)), [("Beach", 1, 1)]);
}

fn chip_of(path: &str) -> Chip {
    Chip { path: path.into(), have: 1, of: 1 }
}

fn groups_of(paths: &[&str]) -> Vec<(String, Vec<String>)> {
    let chips: Vec<Chip> = paths.iter().map(|p| chip_of(p)).collect();
    grouped(&chips).into_iter().map(|g| (g.parent, g.chips.into_iter().map(|(name, _)| name).collect())).collect()
}

/// Given keywords inside the same keyword, when the box groups them, then they share a line
/// naming that keyword and each says only what is below it; a keyword alone below its parent
/// joins the nearest keyword it shares with another, and one that shares none comes first
/// under no name.
#[test]
fn keywords_group_under_the_keyword_they_share() {
    let got = groups_of(&[
        "beach",
        "Places|Italy|Florence",
        "Places|Italy|Rome",
        "Places|Portugal|Lisbon",
        "Places|Portugal|Porto",
        "Transport|Ferry",
        "Transport|Rail|Night Train",
    ]);
    let want: Vec<(String, Vec<String>)> = [
        ("", vec!["beach"]),
        ("Places|Italy", vec!["Florence", "Rome"]),
        ("Places|Portugal", vec!["Lisbon", "Porto"]),
        ("Transport", vec!["Ferry", "Rail|Night Train"]),
    ]
    .into_iter()
    .map(|(p, c)| (p.to_string(), c.into_iter().map(str::to_string).collect()))
    .collect();
    assert_eq!(got, want);
}

/// A keyword and one inside it are both inside their shared parent; a hierarchy with one
/// keyword stays whole, under no name; spelling differences of the parent don't split a group.
#[test]
fn grouping_holds_at_the_edges() {
    assert_eq!(groups_of(&["A|B", "A|B|C"]), [("A".to_string(), vec!["B".to_string(), "B|C".to_string()])]);
    assert_eq!(groups_of(&["Places|Portugal|Lisbon"]), [(String::new(), vec!["Places|Portugal|Lisbon".to_string()])]);
    assert_eq!(groups_of(&["Places|Rome", "places|Athens"]), [("Places".to_string(), vec!["Rome".to_string(), "Athens".to_string()])]);
    assert_eq!(groups_of(&["İstanbul|Köprü", "i̇stanbul|Kule"]).len(), 1, "a parent whose lower case is longer");
    assert!(groups_of(&[]).is_empty());
    // every chip is in exactly one group
    let paths = ["a", "a|b", "a|b|c", "a|d", "e|f", "g"];
    let n: usize = groups_of(&paths).iter().map(|(_, c)| c.len()).sum();
    assert_eq!(n, paths.len());
}

/// Chips fill a row until the next would not fit; one wider than the row has a row to itself,
/// and widths that are not numbers don't break the layout.
#[test]
fn chips_fill_rows() {
    assert_eq!(rows_of(&[40.0, 40.0, 40.0], 100.0, 6.0), [0..2, 2..3]);
    assert_eq!(rows_of(&[40.0, 54.0], 100.0, 6.0).len(), 1, "exactly fits");
    assert_eq!(rows_of(&[300.0, 20.0], 100.0, 6.0), [0..1, 1..2]);
    assert_eq!(rows_of(&[20.0, 300.0, 20.0], 100.0, 6.0), [0..1, 1..2, 2..3]);
    assert!(rows_of(&[], 100.0, 6.0).is_empty());
    assert_eq!(rows_of(&[f32::NAN, f32::INFINITY, 10.0], 100.0, 6.0).iter().map(|r| r.len()).sum::<usize>(), 3);
    assert_eq!(rows_of(&[10.0, 10.0], 0.0, 6.0), [0..1, 1..2], "no room at all");
}

/// Given a whole-name list of 15,000 chips planned from only the first ones it can show, when
/// it is shortened, then "+N more" counts every chip not shown, planned or not; and a plan
/// that fits its lines still says what was left out of it.
#[test]
fn a_shortened_whole_name_list_counts_the_chips_it_did_not_plan() {
    let total = 15_000;
    let (avail, narrow) = (300.0, 40.0);
    let planned = measured(avail);
    assert!(planned < total);
    let plan = path_lines(vec![narrow; planned], total, avail, GAP, false);
    let shown: usize = plan.iter().map(|l| if let api::Line::Chips(_, row) = l { row.len() } else { 0 }).sum();
    assert!(shown > 0 && shown < planned, "{shown} of {planned}");
    assert_eq!(plan.last(), Some(&api::Line::More(total - shown)), "{plan:?}");
    // a plan that would fit its lines (here: one chip) still counts the rest
    assert_eq!(path_lines(vec![narrow], 3, avail, GAP, false).last(), Some(&api::Line::More(2)));
    // asked for whole, every chip is planned and nothing is counted
    let whole = path_lines(vec![narrow; 200], 200, avail, GAP, true);
    assert!(!whole.iter().any(|l| matches!(l, api::Line::More(_))));
}

/// Given a list of more than LINES + SLACK lines, when it isn't asked for whole, then LINES
/// lines show and the rest is counted; a heading is never the last line shown. Asked for
/// whole, it ends in "Show fewer". A shorter list is shown as it is.
#[test]
fn a_long_list_is_shortened_and_says_how_much_is_left() {
    // a heading and 3 chips, a heading and 9 (one chip a row): 14 lines
    let groups = vec![(true, vec![90.0; 3]), (true, vec![90.0; 9])];
    let short = lines(&groups, 100.0, 6.0, false);
    assert_eq!(short.len(), LINES + 1, "{short:?}");
    assert_eq!(short.last(), Some(&api::Line::More(6)), "3 + 3 chips shown: {short:?}");
    let whole = lines(&groups, 100.0, 6.0, true);
    assert_eq!(whole.len(), 15);
    assert_eq!(whole.last(), Some(&api::Line::Fewer));
    // the eighth line would be the second group's heading: it goes too
    let cut = lines(&[(false, vec![90.0; 7]), (true, vec![90.0; 6])], 100.0, 6.0, false);
    assert_eq!(cut.len(), LINES, "{cut:?}");
    assert_eq!(cut.last(), Some(&api::Line::More(6)));
    assert!(cut.iter().all(|l| !matches!(l, api::Line::Heading(_))), "{cut:?}");
    // within the slack: whole, with neither button
    let fits = lines(&[(true, vec![90.0; 9])], 100.0, 6.0, false);
    assert_eq!(fits.len(), 10);
    assert!(fits.iter().all(|l| matches!(l, api::Line::Heading(_) | api::Line::Chips(..))));
    assert_eq!(lines(&[(true, vec![90.0; 9])], 100.0, 6.0, true), fits, "nothing to show fewer of");
    assert!(lines(&[], 100.0, 6.0, false).is_empty());
    assert!(lines(&[(true, vec![])], 100.0, 6.0, false).is_empty(), "a group without chips has no heading");
}

/// Given a library with Places › Lisbon, the box offers it for "lis" (not for photos that all
/// have it), says a name the library lacks would be created (inside the default parent when
/// there is one), and offers nothing for nothing.
#[test]
fn the_box_offers_what_matches_and_says_what_is_new() {
    use lightcraft_engine::catalog::keywords::KeywordInfo;
    let (mut c, _) = library(&[&["Places|Lisbon", "sea"], &["Places|Porto"]]);
    let got = offers(&c, &[], "lis");
    assert_eq!(got.keywords, ["Places|Lisbon"]);
    assert_eq!(got.create.as_deref(), Some("lis"), "“lis” itself is no keyword");
    assert!(offers(&c, &["Places|Lisbon".into()], "lis").keywords.is_empty(), "they all have it");
    assert_eq!(offers(&c, &[], " SEA ").create, None, "the library has sea");
    assert_eq!(offers(&c, &[], "places").create, None, "and Places, which holds keywords");
    assert_eq!(offers(&c, &[], "  "), Offers::default());
    assert_eq!(offers(&c, &[], " | "), Offers::default());
    c.apply(Op::SetKeyword { path: "Inbox".into(), info: Some(KeywordInfo { new_keywords_inside: true, ..KeywordInfo::default() }) }).unwrap();
    assert_eq!(offers(&c, &[], "harbour").create.as_deref(), Some("Inbox|harbour"));
    assert_eq!(offers(&c, &[], "a|b").create.as_deref(), Some("a|b"), "a path typed whole goes where it says");
    assert!(offers(&c, &[], "p").keywords.len() <= OFFERS);
}

/// A keyword two photos spell differently is offered once.
#[test]
fn a_keyword_spelled_two_ways_is_one_offer() {
    let (c, _) = library(&[&["Lisbon"], &["lisbon"], &["LISBON", "Lisboa"]]);
    let got = offers(&c, &[], "lis").keywords;
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got.iter().any(|k| k.eq_ignore_ascii_case("lisbon")) && got.contains(&"Lisboa".to_string()));
}

/// Groups follow the tree: a keyword's groups come right after it, before a keyword whose name
/// merely starts the same.
#[test]
fn groups_are_in_the_trees_order() {
    let parents: Vec<String> =
        groups_of(&["Portugal|a", "Portugal|b", "Port|Docks|j", "Port|Docks|k", "Port|x", "Port|y"]).into_iter().map(|(p, _)| p).collect();
    assert_eq!(parents, ["Port", "Port|Docks", "Portugal"]);
}

/// However wide the box, more chips are measured than a shortened list can show: the lines
/// shown are planned with their real widths.
#[test]
fn enough_chips_are_measured_for_the_lines_shown() {
    for avail in [0.0, 60.0, 224.0, 474.0, 1500.0, 6000.0, f32::NAN, f32::INFINITY, -5.0] {
        let limit = measured(avail);
        assert!(limit > LINES + 2, "{avail}: {limit}");
        if avail.is_finite() && avail > 0.0 {
            // the narrowest chips there can be, a gap apart: those of the lines shown
            let narrowest = chip_edges(true) + 4.0;
            let fit = (LINES + 2 + 1) * ((avail / (narrowest + GAP)) as usize + 1);
            assert!(limit >= fit, "{avail}: {limit} < {fit}");
        }
    }
    // a wide box: the lines shown are full rows, not one chip each past the 128th
    let widths = vec![40.0; 300];
    let limit = measured(1500.0);
    let planned: Vec<f32> = widths.iter().enumerate().map(|(i, w)| if i < limit { *w } else { 1500.0 }).collect();
    assert_eq!(lines(&[(false, planned)], 1500.0, GAP, false), lines(&[(false, widths)], 1500.0, GAP, false));
}

/// What is typed is what follows the last comma; what came before it goes along when an offer
/// is taken.
#[test]
fn typing_is_what_follows_the_last_comma() {
    let (c, _) = library(&[&["sea"]]);
    assert_eq!(typing("sea, lis "), "lis");
    assert_eq!(typing("lis"), "lis");
    assert_eq!(typing("sea,"), "");
    assert_eq!(typing(""), "");
    assert_eq!(typed_before(&c, "sea, , beach ,lis"), ["sea", "beach"]);
    assert!(typed_before(&c, "lis").is_empty());
}

/// In the Add keyword box, `>` and `<` mark a hierarchy as `|` does, unless the name as written
/// is a keyword the library has.
#[test]
fn the_add_keyword_box_reads_greater_and_less_than_as_levels() {
    let (c, _) = library(&[&["sea", "a > b"]]);
    assert_eq!(typed_names(&c, "animal > dog, cat < animal, x|y"), ["animal|dog", "animal|cat", "x|y"]);
    assert_eq!(typed_names(&c, "a > b, sea"), ["a > b", "sea"], "a keyword the library has is read as written");
    assert_eq!(typed_before(&c, "animal > dog, lis"), ["animal|dog"]);
    // the offers say what Return gives
    assert_eq!(offers(&c, &[], "animal > dog").create.as_deref(), Some("animal|dog"));
    assert_eq!(offers(&c, &[], "a > b").create, None, "the library has `a > b`");
    let (c, _) = library(&[&["animal|dog"]]);
    let got = offers(&c, &[], "dog < animal");
    assert_eq!((got.keywords, got.create), (vec!["animal|dog".to_string()], None), "the library has animal|dog");
    // a keyword inside another whose own name holds `>` is read as written too
    let (c, _) = library(&[&["Inbox|a > b"]]);
    assert_eq!(typed_names(&c, "a > b, x > y"), ["a > b", "x|y"]);
    assert_eq!(offers(&c, &[], "a > b").keywords, ["Inbox|a > b"]);
    // a part of such a name still offers it, after the keywords for the levels
    let (c, _) = library(&[&["a > boat", "a|bow"]]);
    assert_eq!(offers(&c, &[], "a > bo").keywords, ["a|bow", "a > boat"]);
}

/// The grouped box's suggestions say a keyword's own name; two with the same name say their
/// whole paths, so they can be told apart.
#[test]
fn suggestions_are_named_apart() {
    let paths: Vec<String> = ["Italy|Rome|Market", "Spain|Madrid|market", "Places|Lisbon", "sea"].iter().map(|s| s.to_string()).collect();
    assert_eq!(suggestion_names(&paths), ["Italy › Rome › Market", "Spain › Madrid › market", "Lisbon", "sea"]);
    assert!(suggestion_names(&[]).is_empty());
}

/// "Keywords & Containing Keywords": every level of the selection's keywords, flat, each
/// counted once per photo.
#[test]
fn containing_keywords_are_every_level() {
    let (c, ids) = library(&[&["travel|Italy|Rome", "travel|Spain"], &["travel|Italy"]]);
    assert_eq!(shown(&with_containing(&c, &ids)), [("Italy", 2, 2), ("Rome", 1, 2), ("Spain", 1, 2), ("travel", 2, 2)]);
}

fn edit(add: &[&str], remove: &[&str]) -> Entered {
    Entered { add: add.iter().map(|s| s.to_string()).collect(), remove: remove.iter().map(|s| s.to_string()).collect() }
}

/// The Enter Keywords text is the selection's keywords with their paths, commas between them, and
/// an asterisk after one only some of the selected photos have; left as it is, it changes nothing.
#[test]
fn the_entered_text_is_the_selections_keywords() {
    let (c, ids) = library(&[&["Places|Lisbon", "beach"], &["beach"]]);
    let start = chips(&c, &ids);
    let text = entered_text(&start);
    assert_eq!(text, "beach, Places|Lisbon*");
    assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, " beach ,\nPlaces | Lisbon * "), Ok(Entered::default()), "spaces and new lines");
    assert_eq!(entered(&c, &start, "BEACH, places|lisbon*"), Ok(Entered::default()), "another case is the same keyword");
    assert_eq!(entered_text(&[]), "");
}

/// A keyword left out of the text is taken off every selected photo; a name typed goes to every
/// one of them; a partial keyword without its asterisk goes to all of them.
#[test]
fn an_edit_adds_and_removes_for_every_selected_photo() {
    let (c, ids) = library(&[&["Places|Lisbon", "beach"], &["beach", "sea"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, "Places|Lisbon*, sea*"), Ok(edit(&[], &["beach"])));
    assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, sea*, harbor, Places|Porto"), Ok(edit(&["harbor", "Places|Porto"], &[])));
    assert_eq!(entered(&c, &start, "beach, Places|Lisbon, sea*"), Ok(edit(&["Places|Lisbon"], &[])), "made common");
    assert_eq!(entered(&c, &start, "beach, harbor, HARBOR"), Ok(edit(&["harbor"], &["Places|Lisbon", "sea"])), "named once");
    assert_eq!(entered(&c, &start, ""), Ok(edit(&[], &["beach", "Places|Lisbon", "sea"])), "an empty box clears them");
    assert_eq!(entered(&c, &start, " , | ,"), Ok(edit(&[], &["beach", "Places|Lisbon", "sea"])), "nothing but separators");
}

/// Containing keywords and synonyms are not part of the text: they stay derived, and an edit
/// never assigns them.
#[test]
fn containing_keywords_and_synonyms_stay_out_of_the_text() {
    use lightcraft_engine::catalog::keywords::KeywordInfo;
    let (mut c, ids) = library(&[&["Places|Lisbon"]]);
    c.apply(Op::SetKeyword { path: "Places|Lisbon".into(), info: Some(KeywordInfo { synonyms: vec!["Lisboa".into()], ..KeywordInfo::default() }) })
        .unwrap();
    let start = chips(&c, &ids);
    assert_eq!(entered_text(&start), "Places|Lisbon");
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
}

/// An asterisk marks a keyword only some photos have; after any other name it is refused, and the
/// error names what was typed.
#[test]
fn an_asterisk_after_another_name_is_refused() {
    let (c, ids) = library(&[&["beach", "sea"], &["beach"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, "beach*, sea*"), Err("beach*".to_string()), "every photo has beach");
    assert_eq!(entered(&c, &start, "beach, sea*, harbor*"), Err("harbor*".to_string()), "a new name");
    assert_eq!(entered(&c, &start, "beach, *"), Err("*".to_string()));
}

/// A keyword whose name holds a comma is one name in the text: left as it is, it changes
/// nothing, and it can be marked, made common or taken off like any other.
#[test]
fn a_keyword_with_a_comma_is_one_name() {
    let (c, ids) = library(&[&["Places|Paris, France", "beach", "Lyon, Rhône, France"], &["beach"]]);
    let start = chips(&c, &ids);
    let text = entered_text(&start);
    assert_eq!(text, "beach, \"Lyon, Rhône, France\"*, \"Places|Paris, France\"*");
    assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "beach, \"Places|Paris, France\""), Ok(edit(&["Places|Paris, France"], &["Lyon, Rhône, France"])));
    assert_eq!(entered(&c, &start, "beach,\nPlaces | Paris, France * , Lyon, Rhône, France*"), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "beach, Places|Paris, France"), Ok(edit(&["Places|Paris, France"], &["Lyon, Rhône, France"])));
    assert_eq!(entered(&c, &start, "Paris, France"), Ok(edit(&["Paris", "France"], &["beach", "Lyon, Rhône, France", "Places|Paris, France"])));
    let (c, ids) = library(&[&["Paris, France"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "on every photo");
    // beside keywords named by its pieces, a name with a comma is the quoted one only
    let (c, ids) = library(&[&["a", "b", "a, b"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered_text(&start), "a, \"a, b\", b");
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "b, \"a, b\", a"), Ok(Entered::default()), "reordered");
    assert_eq!(entered(&c, &start, "a, b"), Ok(edit(&[], &["a, b"])), "its entry deleted");
    assert_eq!(entered(&c, &start, "a, b, a, b"), Ok(edit(&[], &["a, b"])));
    assert_eq!(entered(&c, &start, "\"a, b\", a"), Ok(edit(&[], &["b"])));
    // the same when it is a partial keyword
    let (c, ids) = library(&[&["a", "b", "a, b"], &["a", "b"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered_text(&start), "a, \"a, b\"*, b");
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "a, b"), Ok(edit(&[], &["a, b"])), "its entry deleted");
    assert_eq!(entered(&c, &start, "a, b, \"a, b\""), Ok(edit(&["a, b"], &[])), "made common");
}

/// A name in double quotes holding a comma is read as one name, whether the selection, the
/// library or neither has it; an unclosed quote leaves the pieces apart.
#[test]
fn a_quoted_name_with_a_comma_is_one_name() {
    let (c, ids) = library(&[&["beach"], &["beach"], &["Places|Rome, Italy"]]);
    let start = chips(&c, &ids[..2]);
    assert_eq!(entered(&c, &start, "beach, \"Paris, France\""), Ok(edit(&["Paris, France"], &[])), "a new name");
    assert_eq!(entered(&c, &start, " \"Places|Rome, Italy\" ,beach"), Ok(edit(&["Places|Rome, Italy"], &[])), "in the library");
    assert_eq!(entered(&c, &start, "\"a, b, c\""), Ok(edit(&["a, b, c"], &["beach"])));
    assert_eq!(entered(&c, &start, "beach, \"Paris, France"), Ok(edit(&["\"Paris", "France"], &[])), "unclosed");
    assert_eq!(entered(&c, &start, "\"Paris\nFrance\", beach"), Ok(edit(&["\"Paris", "France\""], &[])), "not across a new line");
}

/// A keyword whose name holds a new line is read as one name, as one holding a comma is.
#[test]
fn a_keyword_with_a_line_break_is_one_name() {
    let (c, ids) = library(&[&["a\nb", "beach", "x,\ny"], &["beach"]]);
    let start = chips(&c, &ids);
    let text = entered_text(&start);
    assert_eq!(text, "\"a\nb\"*, beach, \"x,\ny\"*");
    assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "beach, a\nb"), Ok(edit(&["a\nb"], &["x,\ny"])));
    assert_eq!(entered(&c, &start, "beach\na"), Ok(edit(&["a"], &["a\nb", "x,\ny"])));
    let (c, ids) = library(&[&["a\nb"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "on every photo");
}

/// A keyword on every photo whose own name ends in an asterisk is written in quotes and kept when
/// the text is left as it is; one only some photos have is marked with a second asterisk.
#[test]
fn a_keyword_ending_in_an_asterisk_is_kept() {
    let (c, ids) = library(&[&["star*", "beach", "sea*"], &["star*", "beach"]]);
    let start = chips(&c, &ids);
    let text = entered_text(&start);
    assert_eq!(text, "beach, sea**, \"star*\"");
    assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "beach, star*"), Ok(edit(&[], &["sea*"])), "without its quotes");
    assert_eq!(entered(&c, &start, "beach, \"sea*\", \"star*\""), Ok(edit(&["sea*"], &[])), "a quoted partial goes to all");
    assert_eq!(entered(&c, &start, "beach, \"harbor*\""), Err("\"harbor*\"".to_string()), "a new name with an asterisk");
    // a partial `star` beside a common `star*`: each reads differently, and either can go
    let (c, ids) = library(&[&["star*", "star"], &["star*"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered_text(&start), "star*, \"star*\"");
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "\"star*\""), Ok(edit(&[], &["star"])));
    assert_eq!(entered(&c, &start, "star*"), Ok(edit(&[], &["star*"])));
    // a keyword every photo has that is itself in quotes keeps them
    let (c, ids) = library(&[&["\"quoted\""]]);
    let start = chips(&c, &ids);
    assert_eq!(entered_text(&start), "\"\"\"quoted\"\"\"");
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
}

/// A keyword whose name holds a double quote is written in double quotes with that one written
/// twice, so that the text left as it is changes nothing, beside keywords spelled like its pieces
/// too.
#[test]
fn a_keyword_with_a_double_quote_reads_back() {
    let sets: [&[&str]; 6] = [
        &["a", "b\"", "a\", b"],
        &["a", "b\"", "a\"", "b"],
        &["a\", b"],
        &["\"b", "c\""],
        &["\"quoted\"", "say \"hi\", there", "\"a, b"],
        &["x", "a\"\"b"],
    ];
    for set in sets {
        let (c, ids) = library(&[set]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "{set:?} on every photo: {}", entered_text(&start));
        // each one only some photos have
        let (c, ids) = library(&[set, &["x"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "{set:?} partial: {}", entered_text(&start));
    }
    let (c, ids) = library(&[&["a", "b\"", "a\", b"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered_text(&start), "a, \"a\"\", b\", \"b\"\"\"");
    assert_eq!(entered(&c, &start, "a, \"b\"\"\""), Ok(edit(&[], &["a\", b"])), "its entry deleted");
    assert_eq!(entered(&c, &start, "a, b\""), Ok(edit(&[], &["a\", b"])), "written without its quotes");
}

/// A new name goes inside the default parent, as one typed in the Add keyword box does.
#[test]
fn a_new_name_goes_inside_the_default_parent() {
    use lightcraft_engine::catalog::keywords::KeywordInfo;
    let (mut c, ids) = library(&[&["beach"]]);
    c.apply(Op::SetKeyword { path: "Inbox".into(), info: Some(KeywordInfo { new_keywords_inside: true, ..KeywordInfo::default() }) }).unwrap();
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, "beach, harbor"), Ok(edit(&["Inbox|harbor"], &[])));
}

/// `>` and `<` mark a hierarchy as `|` does: `animal > dog` and `dog < animal` are both
/// `animal|dog`, for a new name, a keyword of the selection and one marked with its asterisk. A
/// keyword whose own name holds one of them, and a name in double quotes, are read as written.
#[test]
fn a_hierarchy_is_written_with_greater_or_less_than() {
    let (c, ids) = library(&[&["beach", "Places|Lisbon"], &["beach"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, animal > dog, cat < animal"), Ok(edit(&["animal|dog", "animal|cat"], &[])));
    assert_eq!(entered(&c, &start, "beach, Places > Lisbon*"), Ok(Entered::default()), "a partial keyword marked");
    assert_eq!(entered(&c, &start, "beach, Lisbon < Places*"), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "beach, Places > Lisbon"), Ok(edit(&["Places|Lisbon"], &[])), "made common");
    assert_eq!(entered(&c, &start, "beach, a > b > c, z < y < x"), Ok(edit(&["a|b|c", "x|y|z"], &["Places|Lisbon"])), "deeper levels");
    assert_eq!(entered(&c, &start, "beach, \"a > b\""), Ok(edit(&["a > b"], &["Places|Lisbon"])), "in quotes, as written");
    assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, animal >"), Ok(edit(&["animal"], &[])), "an empty level after a mark");
    assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, < animal"), Ok(edit(&["animal"], &[])), "an empty level before a mark");
    // a keyword whose name holds a comma is one name written with `>` too
    let (c, ids) = library(&[&["Places|Paris, France", "beach"], &["beach"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, "beach, Places > Paris, France*"), Ok(Entered::default()));
    assert_eq!(entered(&c, &start, "beach, Places > Paris, France"), Ok(edit(&["Places|Paris, France"], &[])));
    let (c, ids) = library(&[&["x>y"], &["beach"]]);
    let start = chips(&c, &ids);
    assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "a name holding > reads back");
    assert_eq!(entered(&c, &start, "x>y, beach*"), Ok(edit(&["x>y"], &[])), "made common as written");
    // the text of a keyword holding `>` or `<`, pasted into the box of photos without it
    let (c, ids) = library(&[&["x>y", "y<z"], &["beach"]]);
    let text = entered_text(&chips(&c, &ids[..1]));
    assert_eq!(text, "\"x>y\", \"y<z\"");
    let other = chips(&c, &ids[1..]);
    assert_eq!(entered(&c, &other, &format!("beach, {text}")), Ok(edit(&["x>y", "y<z"], &[])), "read as written in another selection");
}

fn session_with(keywords: &[&[&str]]) -> (Session, Vec<PhotoId>) {
    let mut s = Session::new();
    let mut ids = Vec::new();
    for (at, kws) in keywords.iter().enumerate() {
        let id = s.catalog.alloc_photo_id();
        let mut p = Photo::new(id, Source::Demo { scene: at as u32 }, "a.jpg", "JPEG", 3, 2, "2026-01-01");
        p.meta.keywords = kws.iter().map(|s| s.to_string()).collect();
        s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        ids.push(id);
    }
    (s, ids)
}

#[test]
fn chip_and_suggestion_commands_map_to_registered_metadata_and_reject_a_stale_owner() {
    let (mut s, ids) = session_with(&[&["beach", "Weddings"], &["beach"], &["sea"]]);
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let first = owner(&s, 7);
    assert!(owner_matches(&s, &first));
    assert!(selection_matches(&s, &first));

    assert_eq!(
        commands(&s, &Change::Add { owner: first.clone(), keyword: "sea".into() }).unwrap(),
        vec![("photo.setMeta", json!({"addKeywords":["sea"]}))]
    );
    assert_eq!(
        commands(&s, &Change::Remove { owner: first.clone(), path: "beach".into(), have: 2 }).unwrap(),
        vec![("photo.setMeta", json!({"removeKeywords":["beach"]}))]
    );

    // The same photos with another active photo are another panel owner for selection-scoped
    // controls; the command refuses the old owner.
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[1]})).unwrap();
    assert!(!owner_matches(&s, &first));
    assert!(selection_matches(&s, &first), "explicit ids still name the same selected photos");
    assert!(commands(&s, &Change::Add { owner: first.clone(), keyword: "sea".into() }).is_err());
    assert!(commands(&s, &Change::Remove { owner: first.clone(), path: "beach".into(), have: 2 }).is_err());
    assert!(commands(&s, &Change::ToggleSet { owner: first.clone(), index: 1 }).is_err());

    // Another selection, another library generation, and another photo set are all refused.
    let fresh = owner(&s, 8);
    s.execute("library.select", &json!({"ids":[ids[1]]})).unwrap();
    assert!(commands(&s, &Change::Add { owner: fresh.clone(), keyword: "sea".into() }).is_err());
    assert!(commands(&s, &Change::Add { owner: Owner { library: fresh.library + 1, ..fresh.clone() }, keyword: "sea".into() }).is_err());
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    assert!(!owner_matches(&s, &fresh), "the old active photo differs from the current one");
    let current = owner(&s, 9);
    assert!(owner_matches(&s, &current), "a fresh owner of the same selection and active photo is current");
}

#[test]
fn add_many_enter_sets_paint_commands_validate_and_map() {
    let (mut s, ids) = session_with(&[&["beach"], &["sea"], &["pier"]]);
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let owner = owner(&s, 4);
    let selected: std::sync::Arc<[u64]> = ids[..2].iter().map(|id| id.0).collect::<Vec<_>>().into();

    assert_eq!(
        commands(&s, &Change::AddMany { owner: owner.clone(), ids: selected.clone(), keywords: vec!["harbor".into(), "sea".into()] }).unwrap(),
        vec![("photo.setMeta", json!({"ids": selected.as_ref(), "addKeywords":["harbor","sea"]}))]
    );
    assert!(commands(&s, &Change::AddMany { owner: owner.clone(), ids: vec![ids[2].0].into(), keywords: vec!["harbor".into()] }).is_err());
    assert!(commands(&s, &Change::AddMany { owner: owner.clone(), ids: vec![].into(), keywords: vec!["harbor".into()] }).unwrap().is_empty());

    assert_eq!(
        commands(&s, &Change::Enter { owner: owner.clone(), ids: selected.clone(), add: vec!["harbor".into()], remove: vec!["beach".into()] })
            .unwrap(),
        vec![("photo.setMeta", json!({"ids": selected.as_ref(), "addKeywords":["harbor"], "removeKeywords":["beach"]}))]
    );
    assert!(commands(&s, &Change::Enter { owner: owner.clone(), ids: selected.clone(), add: vec![], remove: vec![] }).unwrap().is_empty());
    assert!(
        commands(&s, &Change::Enter { owner: owner.clone(), ids: vec![].into(), add: vec!["harbor".into()], remove: vec![] }).unwrap().is_empty()
    );
    assert!(commands(&s, &Change::Enter { owner: owner.clone(), ids: vec![ids[2].0].into(), add: vec!["harbor".into()], remove: vec![] }).is_err());

    // An Enter draft stays valid when only the active photo of the same selection changes: it
    // edits its captured ids, not whatever photo the panel now shows.
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[1]})).unwrap();
    assert!(commands(&s, &Change::Enter { owner: owner.clone(), ids: selected.clone(), add: vec!["harbor".into()], remove: vec![] }).is_ok());
    // But another selection is refused, even if it has the same size.
    s.execute("library.select", &json!({"ids":[ids[1],ids[2]],"active":ids[2]})).unwrap();
    assert!(commands(&s, &Change::Enter { owner: owner.clone(), ids: selected.clone(), add: vec!["harbor".into()], remove: vec![] }).is_err());

    assert_eq!(commands(&s, &Change::UseSet { name: "Trip".into() }).unwrap(), vec![("keyword.useSet", json!({"name":"Trip"}))]);
    assert_eq!(commands(&s, &Change::DeleteSet { name: "Trip".into() }).unwrap(), vec![("keyword.deleteSet", json!({"name":"Trip"}))]);
    assert_eq!(commands(&s, &Change::Paint { keyword: Some("sea".into()) }).unwrap(), vec![("tool.keywordPainter", json!({"keyword":"sea"}))]);
    assert_eq!(commands(&s, &Change::Paint { keyword: None }).unwrap(), vec![("tool.keywordPainter", json!({"keyword":null}))]);
}

#[test]
fn keyword_sets_describe_recent_and_saved_choices_and_toggles_validate_slots() {
    let (mut s, ids) = session_with(&[&["beach"], &["sea"]]);
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let owner = owner(&s, 1);
    s.recent_keywords = vec!["sea".into(), "beach".into()];
    let sets = keyword_sets(&s);
    assert_eq!(sets.current, RECENT);
    assert!(sets.recent);
    assert_eq!(sets.names, [RECENT.to_string()]);
    assert_eq!(sets.slots, ["sea", "beach"]);

    s.keyword_sets = vec![lightcraft_engine::cmd::keywords::KeywordSet { name: "Trip".into(), keywords: vec!["beach".into(), "sea".into()] }];
    s.keyword_set = Some("Trip".into());
    let sets = keyword_sets(&s);
    assert_eq!(sets.current, "Trip");
    assert!(!sets.recent);
    assert_eq!(sets.names, [RECENT.to_string(), "Trip".to_string()]);
    assert_eq!(sets.slots, ["beach", "sea"]);

    assert_eq!(commands(&s, &Change::ToggleSet { owner: owner.clone(), index: 2 }).unwrap(), vec![("keyword.toggleFromSet", json!({"index":2}))]);
    assert!(commands(&s, &Change::ToggleSet { owner: owner.clone(), index: 0 }).is_err());
    assert!(commands(&s, &Change::ToggleSet { owner: owner.clone(), index: 10 }).is_err());
    assert!(commands(&s, &Change::ToggleSet { owner: Owner { active: None, ..owner.clone() }, index: 1 }).is_err());
}

#[test]
fn suggestions_and_common_keywords_follow_the_selection() {
    let (mut s, ids) = session_with(&[&["beach", "Weddings"], &["beach"], &["Places|Portugal|Lisbon", "Weddings"]]);
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[0]})).unwrap();
    let selection = s.selected();
    let have: Vec<String> = chips(&s.catalog, &selection).into_iter().filter(|c| c.on_all()).map(|c| c.path).collect();
    assert_eq!(have, ["beach"]);
    let hinted = suggestions(&s.catalog, &have, "", 12);
    assert!(hinted.contains(&"Weddings".to_string()), "a keyword only some selected photos have is suggested");
    assert!(hinted.contains(&"Places|Portugal|Lisbon".to_string()), "the other photo's keyword is suggested");
    assert!(!hinted.contains(&"beach".to_string()), "one every selected photo has is not suggested");
    assert_eq!(distinct(&s.catalog, &[ids[0], ids[0], ids[1]]).len(), 2);
    assert!(keywords::chips(&s.catalog, &[]).is_empty());
}
