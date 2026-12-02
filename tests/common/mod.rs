#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use laralocale::{LaralocaleServiceProvider, LocaleConfig};
use laratext::{LaratextServiceProvider, Text, TextsConfig, text};
use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::testing::prelude::*;
use laravel::view::view;
use serde_json::{Value, json};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A directory of its own for one test's application: its `lang` folder, its views and the files
/// the scanner reads.
pub fn fresh_base() -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "laratext-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));

    std::fs::create_dir_all(base.join("resources/views")).expect("a views directory");
    std::fs::create_dir_all(base.join("lang")).expect("a lang directory");

    base
}

/// The base path of the running test's application.
pub fn base() -> PathBuf {
    laravel::config().app.base_path.clone()
}

/// Write a file under the base path of the running test's application.
pub fn put(relative: &str, content: &str) -> PathBuf {
    let path = base().join(relative);

    std::fs::create_dir_all(path.parent().expect("a parent directory")).expect("a directory");
    std::fs::write(&path, content).expect("a file");

    path
}

/// Write the language file of a locale.
pub fn lang(locale: &str, lines: Value) -> PathBuf {
    put(&format!("lang/{locale}.json"), &lines.to_string())
}

/// Read a language file back.
pub fn read_lang(locale: &str) -> Value {
    let content = std::fs::read_to_string(base().join(format!("lang/{locale}.json"))).expect("a language file");

    serde_json::from_str(&content).expect("valid JSON")
}

pub fn exists(relative: &str) -> bool {
    base().join(relative).exists()
}

/// The routes the tests use: pages that render templates and call the helpers.
pub struct Routes;

impl ServiceProvider for Routes {
    fn register(&self, app: &mut Registrar) {
        app.routing().web(|route| {
            route.get("/page", page);
            route.get("/hello", hello);
            route.get("/frontend", frontend);
        });
    }
}

async fn page() -> laravel::Result<laravel::view::Html> {
    view("page", json!({ "user": "Ana", "items": 5 })).render()
}

async fn hello() -> String {
    text!("hello_mate")
}

async fn frontend() -> laravel::http::Json<Value> {
    laravel::http::Json(serde_json::to_value(Text::frontend(["header"], None)).expect("a payload"))
}

pub fn configure() -> ApplicationBuilder {
    configure_with(LaratextServiceProvider::new())
}

pub fn configure_with(provider: LaratextServiceProvider) -> ApplicationBuilder {
    let base = fresh_base();

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("APP_BASE_PATH", base.to_string_lossy().to_string())
        .with_providers(move |providers| {
            providers.add(LaralocaleServiceProvider::new().with_detection());
            providers.add(provider.clone());
            providers.add(Routes);
        })
        .with_config(|config, _| {
            config.section_mut::<LocaleConfig>().supported = ["en", "es", "fr", "ru"].map(str::to_owned).to_vec();
        })
}

pub fn create() -> Application {
    configure().create()
}

/// An application whose Laratext settings are changed first.
pub fn with_texts(change: impl Fn(&mut TextsConfig) + Send + Sync + 'static) -> Application {
    configure()
        .with_config(move |config, _| change(config.section_mut::<TextsConfig>()))
        .create()
}

/// A sleeper that records the waits instead of sitting through them.
#[derive(Default)]
pub struct Waits(pub std::sync::Mutex<Vec<f64>>);

#[async_trait::async_trait]
impl laratext::Sleeper for Waits {
    async fn sleep(&self, seconds: f64) {
        self.0.lock().expect("the waits").push(seconds);
    }
}

impl Waits {
    pub fn recorded(&self) -> Vec<f64> {
        self.0.lock().expect("the waits").clone()
    }
}

/// Texts, `[key => text]`.
pub fn texts<const N: usize>(pairs: [(&str, &str); N]) -> laratext::Texts {
    pairs
        .into_iter()
        .map(|(key, text)| (key.to_owned(), text.to_owned()))
        .collect()
}

pub fn languages<const N: usize>(codes: [&str; N]) -> Vec<String> {
    codes.map(str::to_owned).to_vec()
}
