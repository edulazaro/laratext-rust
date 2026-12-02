mod common;

use laratext::sources::{Language, extract_texts, project_files, scan_project};
use laravel::testing::prelude::*;

use common::{base, create, put, with_texts};

const RUST: &str = include_str!("fixtures/sample.rs");
const TEMPLATE: &str = include_str!("fixtures/sample.html");

fn pairs(content: &str, language: Language) -> Vec<(String, String)> {
    extract_texts(content, language).into_iter().collect()
}

fn get<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(known, _)| known == key)
        .map(|(_, text)| text.as_str())
}

#[test]
fn it_extracts_the_calls_of_a_rust_file() {
    let found = pairs(RUST, Language::Rust);

    let expected = [
        ("key.simple.rs", "Simple Rust value"),
        ("key.single.inside.rs", "Rust with 'single' quotes inside"),
        ("key.double.inside.rs", "Rust with \"double\" quotes inside"),
        ("key.alone.get", "Get"),
        ("key.helper", "Helper function call"),
        ("key.nospace", "No space in call"),
        ("key.macro", "Macro call"),
        ("key.alone_macro", "Alone Macro"),
        ("key.welcome_user", "Welcome, :name!"),
        ("key.items_in_cart", "You have :count items in your cart, :name."),
        ("key.order_status", "Your order #:order_id is :status."),
        (
            "key.placeholder_escaped",
            "This is a placeholder: ':name' that should not replace.",
        ),
        ("key.multiline", "First line\nsecond line"),
        ("key.raw", "Raw \"quoted\" text"),
        ("key.continued", "A long text on two lines"),
        ("key.unicode", "Café A"),
        ("key.after_the_dynamic_ones", "Still read"),
    ];

    for (key, text) in expected {
        assert_eq!(get(&found, key), Some(text), "{key}");
    }

    assert_eq!(found.len(), expected.len(), "nothing else is read: {found:?}");
}

#[test]
fn it_extracts_the_calls_of_a_template() {
    let found = pairs(TEMPLATE, Language::Template);

    let expected = [
        ("key.simple", "Simple value"),
        ("key.single.inside", "Value with 'single' quotes inside"),
        ("key.double.inside", "Value with \"double\" quotes inside"),
        ("key.escaped.double", "Value with escaped \"double\" quotes"),
        ("key.escaped.single", "Value with escaped 'single' quotes"),
        ("key.welcome_user", "Welcome, :name!"),
        ("key.items_in_cart", "You have :count items in your cart, :name."),
        ("key.file_uploaded", ":count file uploaded."),
        ("key.order_status", "Your order #:order_id is :status."),
        (
            "key.placeholder_escaped",
            "This is a placeholder: ':name' that should not replace.",
        ),
        ("key.alone_page", "Alone Page"),
        ("pages.contact_us", "Contact Us"),
        ("web.property.image", "Image"),
        ("web.property.plan", "Plan"),
    ];

    for (key, text) in expected {
        assert_eq!(get(&found, key), Some(text), "{key}");
    }

    assert_eq!(found.len(), expected.len(), "nothing else is read: {found:?}");
}

#[test]
fn a_dynamic_key_does_not_swallow_the_calls_after_it() {
    let found = pairs(
        "{{ text('rooms.' ~ image.label, image.label) }}\n<a href=\"foo\">bar</a>\n{{ text('web.property.image', 'Image') }}\n{{ text('web.property.plan', 'Plan') }}",
        Language::Template,
    );

    assert_eq!(get(&found, "web.property.image"), Some("Image"));
    assert_eq!(get(&found, "web.property.plan"), Some("Plan"));

    for (key, _) in &found {
        assert!(!key.contains("<a href"), "no key may contain code: {key}");
        assert!(!key.contains('\n'), "no key may span lines: {key}");
    }
}

#[test]
fn a_dollar_inside_a_key_is_a_valid_key() {
    let found = pairs(r#"text("hol$a", "Hello");"#, Language::Rust);

    assert_eq!(get(&found, "hol$a"), Some("Hello"));
}

#[test]
fn a_call_with_a_text_wins_over_one_with_a_key_alone() {
    let found = pairs(r#"text!("save"); text("save", "Save changes");"#, Language::Rust);

    assert_eq!(get(&found, "save"), Some("Save changes"));
}

#[test]
fn the_text_may_still_span_lines() {
    let found = pairs("text(\"multi\", \"First line\nsecond line\");", Language::Rust);

    assert_eq!(get(&found, "multi"), Some("First line\nsecond line"));
}

#[laravel::test(app = create)]
async fn the_project_scan_reads_rust_and_templates_and_skips_what_php_skips(app: Application) {
    put("src/main.rs", "fn main() { text(\"src.key\", \"From source\"); }");
    put("resources/views/page.html", "{{ text('view.key', 'From a view') }}");
    put("tests/skipped.rs", "text(\"tests.key\", \"Skipped\");");
    put("vendor/pkg/lib.rs", "text(\"vendor.key\", \"Skipped\");");
    put("node_modules/pkg/index.html", "{{ text('node.key', 'Skipped') }}");
    put("storage/framework/views/x.html", "{{ text('storage.key', 'Skipped') }}");
    put("target/debug/build.rs", "text(\"target.key\", \"Skipped\");");
    put("bootstrap/cache/c.rs", "text(\"cache.key\", \"Skipped\");");
    put(".hidden/h.rs", "text(\"hidden.key\", \"Skipped\");");
    put("README.md", "text(\"markdown.key\", \"Skipped\");");

    let texts = scan_project().texts;

    assert_eq!(texts.get("src.key").map(String::as_str), Some("From source"));
    assert_eq!(texts.get("view.key").map(String::as_str), Some("From a view"));
    assert_eq!(texts.len(), 2, "{texts:?}");

    let files = project_files(&base());

    assert_eq!(files.len(), 2);

    let _ = app;
}

#[laravel::test(app = create)]
async fn scripts_are_not_scanned_unless_configured(_app: Application) {
    put("resources/js/Pages/Home.jsx", "text('home.title', \"L'Andorra\")");

    assert!(scan_project().texts.is_empty());
}

fn scripted() -> Application {
    with_texts(|texts| texts.scan.scripts.paths = vec!["resources/js".to_owned()])
}

#[laravel::test(app = scripted)]
async fn scripts_are_scanned_in_the_configured_folders(_app: Application) {
    put(
        "resources/js/Pages/Home.jsx",
        "export default function Home() {\n  const text = useText();\n  return <p title={text('home.title', \"L'Andorra\")}>{text(label, 'Unread')}</p>;\n}",
    );
    put("resources/js/Pages/Home.d.ts", "text('types.only', 'Skipped');");
    put("resources/js/node_modules/x.js", "text('node.only', 'Skipped');");
    put("resources/js/app.min.js", "text('min.only', 'Skipped');");
    put("resources/js/notes.txt", "text('txt.only', 'Skipped');");

    let scan = scan_project();

    assert_eq!(scan.texts.get("home.title").map(String::as_str), Some("L'Andorra"));
    assert_eq!(scan.texts.len(), 1, "{:?}", scan.texts);
    assert_eq!(scan.unreadable.len(), 1);
    assert_eq!(scan.unreadable[0].0, "Pages/Home.jsx");
    assert_eq!(scan.unreadable[0].1, 3);
}
