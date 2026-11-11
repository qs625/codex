use super::*;
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
struct Counts { calls: u64, requested: u64, frees: u64 }
thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<Counts> = const { Cell::new(Counts { calls: 0, requested: 0, frees: 0 }) };
}
struct Allocator;
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;
fn record(size: Option<usize>) {
    let _ = ACTIVE.try_with(|a| {
        if a.get() {
            let _ = COUNTS.try_with(|c| {
                let mut value = c.get();
                if let Some(size) = size { value.calls += 1; value.requested += size as u64; }
                else { value.frees += 1; }
                c.set(value);
            });
        }
    });
}
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { record(Some(l.size())); unsafe { System.alloc(l) } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { record(Some(l.size())); unsafe { System.alloc_zeroed(l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { record(Some(n)); unsafe { System.realloc(p, l, n) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { record(None); unsafe { System.dealloc(p, l) } }
}
struct Window;
impl Window {
    fn begin() -> Self {
        ACTIVE.with(|a| assert!(!a.get()));
        COUNTS.with(|c| c.set(Counts::default()));
        ACTIVE.with(|a| a.set(true));
        Self
    }
    fn finish(self) -> Counts { drop(self); COUNTS.with(Cell::get) }
}
impl Drop for Window {
    fn drop(&mut self) { let _ = ACTIVE.try_with(|a| a.set(false)); }
}

struct Case {
    name: String,
    input: ResponseItem,
    expected: WebSearchItem,
}
// Expected display strings are supplied independently of the tested parser.
fn fixture(name: String, id: Option<&str>, action: Option<WebSearchAction>, detail: &str) -> Case {
    Case {
        name,
        expected: WebSearchItem {
            id: id.unwrap_or_default().into(),
            query: detail.into(),
            action: action.clone().unwrap_or(WebSearchAction::Other),
        },
        input: ResponseItem::WebSearchCall {
            id: id.map(str::to_owned),
            status: Some("completed".into()),
            action,
        },
    }
}
fn cases() -> Vec<Case> {
    let long = "界🙂".repeat(512);
    let long_detail = format!("{long} ...");
    // All three query states cross the complete queries shape matrix.
    let shapes: Vec<(&str, Option<Vec<String>>, &str)> = vec![
        ("none", None, ""),
        ("empty_vec", Some(vec![]), ""),
        ("single_empty", Some(vec!["".into()]), ""),
        ("single", Some(vec!["first".into()]), "first"),
        ("multi", Some(vec!["first".into(), "second".into()]), "first ..."),
        ("first_empty", Some(vec!["".into(), "second".into()]), ""),
        ("unicode", Some(vec!["界🙂".into(), "second".into()]), "界🙂 ..."),
        ("long", Some(vec![long.clone(), "second".into()]), &long_detail),
        ("whitespace", Some(vec![" \n".into(), "second".into()]), " \n ..."),
    ];
    let mut result = Vec::new();
    for (query_name, query, priority) in [
        ("none", None, None),
        ("empty", Some(String::new()), None),
        ("priority", Some("chosen".into()), Some("chosen")),
    ] {
        for (shape, queries, detail) in &shapes {
            let id = match result.len() % 3 { 0 => None, 1 => Some(""), _ => Some("ws") };
            result.push(fixture(
                format!("{query_name}_{shape}"), id,
                Some(WebSearchAction::Search { query: query.clone(), queries: queries.clone() }),
                priority.unwrap_or(detail),
            ));
        }
    }
    for (name, action, detail) in [
        ("absent", None, ""),
        ("other", Some(WebSearchAction::Other), ""),
        ("open_none", Some(WebSearchAction::OpenPage { url: None }), ""),
        ("open_empty", Some(WebSearchAction::OpenPage { url: Some("".into()) }), ""),
        ("open_url", Some(WebSearchAction::OpenPage { url: Some("https://x/界".into()) }), "https://x/界"),
        ("find_both", Some(WebSearchAction::FindInPage { url: Some("url".into()), pattern: Some("pattern".into()) }), "'pattern' in url"),
        ("find_pattern", Some(WebSearchAction::FindInPage { url: None, pattern: Some("".into()) }), "''"),
        ("find_url", Some(WebSearchAction::FindInPage { url: Some("url".into()), pattern: None }), "url"),
        ("find_none", Some(WebSearchAction::FindInPage { url: None, pattern: None }), ""),
    ] {
        result.push(fixture(name.into(), Some("ws-control"), action, detail));
    }
    result
}
fn string_capacity(s: &mut String, values: &mut Vec<(usize, usize)>, reserve: bool) {
    if reserve { s.reserve(31); }
    values.push((s.len(), s.capacity()));
}
fn capacities(input: &mut ResponseItem, reserve: bool) -> (Vec<(usize, usize)>, Option<(usize, usize)>) {
    let ResponseItem::WebSearchCall { id, status, action } = input else { unreachable!() };
    let mut strings = Vec::new();
    for s in [id.as_mut(), status.as_mut()].into_iter().flatten() {
        string_capacity(s, &mut strings, reserve);
    }
    let mut vector = None;
    match action {
        Some(WebSearchAction::Search { query, queries }) => {
            if let Some(s) = query { string_capacity(s, &mut strings, reserve); }
            if let Some(qs) = queries {
                if reserve { qs.reserve(3); }
                vector = Some((qs.len(), qs.capacity()));
                for s in qs { string_capacity(s, &mut strings, reserve); }
            }
        }
        Some(WebSearchAction::OpenPage { url }) => {
            if let Some(s) = url { string_capacity(s, &mut strings, reserve); }
        }
        Some(WebSearchAction::FindInPage { url, pattern }) => {
            for s in [url.as_mut(), pattern.as_mut()].into_iter().flatten() {
                string_capacity(s, &mut strings, reserve);
            }
        }
        _ => {}
    }
    (strings, vector)
}
fn sample(case: &Case) -> serde_json::Value {
    let mut input = case.input.clone();
    let before = capacities(&mut input, true);
    let window = Window::begin();
    let output = parse_turn_item(std::hint::black_box(&input));
    let counts = window.finish();
    let Some(TurnItem::WebSearch(actual)) = &output else { panic!("expected WebSearch"); };
    // Full typed comparisons retain None/Some(empty) omitted by serde.
    assert_eq!(actual.id, case.expected.id);
    assert_eq!(actual.query, case.expected.query);
    assert_eq!(actual.action, case.expected.action);
    assert_eq!(input, case.input);
    assert_eq!(capacities(&mut input, false), before);
    assert_eq!(serde_json::to_value(actual).unwrap(), serde_json::to_value(&case.expected).unwrap());
    // Output Drop, oracle, input preparation and reporting are outside window.
    drop(output);
    json!({"calls":counts.calls, "requested":counts.requested, "frees":counts.frees})
}
#[test]
fn actual_parse_web_search() {
    let cases = cases();
    for case in &cases { sample(case); } // warm, not reported
    let reports: Vec<_> = cases.iter().map(|case| {
        let samples: Vec<_> = (0..32).map(|_| sample(case)).collect();
        json!({"case":case.name, "input":case.input, "expected":case.expected, "samples":samples})
    }).collect();
    std::fs::write(std::env::var("ROUND212_REPORT").unwrap(),
        serde_json::to_vec_pretty(&json!({"oracle":"PASS", "samples_per_case":32, "reports":reports})).unwrap()).unwrap();
}
