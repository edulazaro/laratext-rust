mod common;

use std::process::Command;

use laratext::{Replace, ReplaceValue, Text, choose, make_replacements};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{create, lang};

fn node() -> Option<String> {
    Command::new("node")
        .arg("--version")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|_| "node".to_owned())
}

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// What the JavaScript module computes for the same cases.
fn run_parity(cases: &Value) -> Value {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    let file = std::env::temp_dir().join(format!(
        "laratext-parity-{}-{}.json",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));

    std::fs::write(&file, cases.to_string()).expect("a cases file");

    let output = Command::new("node")
        .arg("tests/js/parity.mjs")
        .arg(&file)
        .current_dir(root())
        .output()
        .expect("node runs");

    let _ = std::fs::remove_file(&file);

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    serde_json::from_slice(&output.stdout).expect("JSON from node")
}

fn replace_of(value: &Value) -> Replace {
    value
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(name, value)| {
                    let value = match value {
                        Value::Null => ReplaceValue::Null,
                        Value::Bool(flag) => ReplaceValue::Bool(*flag),
                        Value::Number(number) => number.as_i64().map_or_else(
                            || ReplaceValue::Float(number.as_f64().unwrap_or_default()),
                            ReplaceValue::Int,
                        ),
                        Value::String(text) => ReplaceValue::Text(text.clone()),
                        other => ReplaceValue::Text(other.to_string()),
                    };

                    (name.clone(), value)
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_javascript_unit_tests_pass() {
    if node().is_none() {
        eprintln!("Node.js is not installed, skipping.");

        return;
    }

    let output = Command::new("node")
        .args(["--test", "tests/js/text.test.mjs"])
        .current_dir(root())
        .output()
        .expect("node runs");

    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn javascript_chooses_plural_forms_like_rust_in_every_language() {
    if node().is_none() {
        eprintln!("Node.js is not installed, skipping.");

        return;
    }

    let plural = std::fs::read_to_string(root().join("resources/js/plural.js")).expect("the plural rules");
    let mut locales: Vec<Value> = plural
        .lines()
        .filter_map(|line| {
            let line = line.strip_prefix("  ")?;
            let (name, rule) = line.split_once(": ")?;

            (rule.trim_end_matches(',').chars().all(|c| c.is_ascii_digit()) && !name.contains(' ')).then(|| json!(name))
        })
        .collect();

    assert_eq!(locales.len(), 280, "every locale of Laravel's MessageSelector");

    locales.push(json!("xx"));

    let numbers = [
        0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 19.0, 20.0, 21.0, 22.0, 25.0,
        100.0, 101.0, 102.0, 103.0, 111.0, 112.0, 0.5, 1.5, 2.5, -1.0, -2.0, -5.0, -21.0,
    ];

    let lines = [
        "a|b|c|d|e|f",
        "{0} none|[1,19] some|[20,*] many",
        "[*,1] few|[2,*] lots",
        "{1} uno|{2} dos|resto|otros",
        " padded | spaced ",
        "only one",
        " { 0 } none| [ 1,19 ] some |[20,*] many|[ 1 , 2 ] spaced comma",
    ];

    let mut cases = Vec::new();
    let mut expected = Vec::new();

    for (index, locale) in locales.iter().enumerate() {
        for number in numbers {
            for line in if index < 12 { &lines[..] } else { &lines[..1] } {
                let locale = locale.as_str().unwrap_or_default();

                cases.push(json!([line, number, locale]));
                expected.push(json!(choose(line, number, locale)));
            }
        }
    }

    let answered = run_parity(&json!({ "choose": cases, "replace": [], "translate": [] }));

    assert_eq!(answered["choose"], Value::Array(expected));
}

#[test]
fn javascript_replaces_placeholders_like_rust() {
    if node().is_none() {
        eprintln!("Node.js is not installed, skipping.");

        return;
    }

    let cases = [
        json!(["Hola :name, :Name, :NAME", { "name": "ana" }]),
        json!([":name / :name_full", { "name": "Ana", "name_full": "Ana López" }]),
        json!(["Vacío: [:value]", { "value": null }]),
        json!([":count elementos", { "count": 3 }]),
        json!([":name y :Name", { "name": "élan" }]),
        json!([":word", { "word": "straße" }]),
        json!(["Sin marcadores", { "name": "x" }]),
        json!(["::name", { "name": "x" }]),
        json!([":Name y :name", { "Name": "Ana" }]),
        json!(["Nada que cambiar", {}]),
    ];

    let expected: Vec<Value> = cases
        .iter()
        .map(|case| {
            json!(make_replacements(
                case[0].as_str().unwrap_or_default(),
                &replace_of(&case[1])
            ))
        })
        .collect();

    let answered = run_parity(&json!({ "choose": [], "replace": cases, "translate": [] }));

    assert_eq!(answered["replace"], Value::Array(expected));
}

#[laravel::test(app = create)]
async fn javascript_text_gives_what_text_gives_in_rust(app: Application) {
    if node().is_none() {
        eprintln!("Node.js is not installed, skipping.");

        return;
    }

    let lines = json!({
        "k.plain": "Hola",
        "k.place": "Hola :name, :NAME",
        "k.plural": "un comentario|:count comentarios",
        "k.ranges": "{0} ninguno|[1,*] :count en total",
        "k.empty": "",
        "k.same": "k.same",
        "k.pipe": "Ctrl|Alt",
    });

    let queries = [
        json!(["k.plain", "Hello", {}]),
        json!(["k.place", "Hello :name", { "name": "ana" }]),
        json!(["k.plural", "one|many", { "count": 1 }]),
        json!(["k.plural", "one|many", { "count": 5 }]),
        json!(["k.plural", "one|many", { "count": "2" }]),
        json!(["k.plural", "one|many", { "count": 1.5 }]),
        json!(["k.ranges", "x", { "count": 0 }]),
        json!(["k.ranges", "x", { "count": 7 }]),
        json!(["k.empty", "Fuente", {}]),
        json!(["k.same", "Fuente", {}]),
        json!(["k.pipe", "x", {}]),
        json!(["k.pipe", "x", { "count": 2 }]),
        json!(["k.missing", "Nuevo :name", { "name": "ana" }]),
        json!(["k.missing", "una cosa|:count cosas", { "count": 1 }]),
        json!(["k.missing", "una cosa|:count cosas", { "count": 1.5 }]),
        json!(["k.missing", "una cosa|:count cosas", { "count": "abc" }]),
        json!(["k.missing", "", {}]),
    ];

    lang("es", lines.clone());

    let expected: Vec<Value> = app
        .scope(async || {
            queries
                .iter()
                .map(|query| {
                    json!(Text::get(
                        query[0].as_str().unwrap_or_default(),
                        query[1].as_str(),
                        &replace_of(&query[2]),
                        Some("es"),
                    ))
                })
                .collect()
        })
        .await;

    let cases: Vec<Value> = queries
        .iter()
        .map(|query| json!([lines, "es", query[0], query[1], query[2]]))
        .collect();

    let answered = run_parity(&json!({ "choose": [], "replace": [], "translate": cases }));

    assert_eq!(answered["translate"], Value::Array(expected));
}
