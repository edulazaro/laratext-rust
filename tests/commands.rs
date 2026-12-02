mod common;

use async_trait::async_trait;
use laratext::{LaratextServiceProvider, TranslateError, Translated, TranslationLocks, Translator, Translators};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{configure, configure_with, create, exists, lang, put, read_lang, with_texts};

fn openai(content: Value) -> Value {
    json!({ "choices": [{ "message": { "content": content.to_string() } }] })
}

fn page(content: &str) {
    put("resources/views/test.html", content);
}

/// A translator that needs no network: it writes the text in capitals, marking the language.
struct Shout;

#[async_trait]
impl Translator for Shout {
    async fn translate(&self, text: &str, _from: &str, to: &[String]) -> Result<Translated, TranslateError> {
        Ok(to
            .iter()
            .map(|language| (language.clone(), format!("{language}:{}", text.to_uppercase())))
            .collect())
    }
}

fn shouting() -> Application {
    configure_with(LaratextServiceProvider::new().translator("shout", || Shout)).create()
}

#[laravel::test(app = create)]
async fn it_scans_and_writes_translations_to_file(app: Application) {
    page("{{ text('pages.home.welcome', 'Welcome') }}");

    let http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "pages.home.welcome": { "en": "Welcome", "es": "Bienvenido", "fr": "Bienvenue" } })),
    );

    let en = common::base().join("lang/en.json");

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("Scanning project for translation keys...")
        .assert_error_output_contains("Found 1 unique keys.")
        .assert_error_output_contains(&format!("Translation file updated: {}", en.display()))
        .assert_error_output_contains("All translations processed.")
        .assert_output_contains("Sending 1 texts to OpenAI for translation into [es, fr]");

    assert_eq!(read_lang("en")["pages.home.welcome"], "Welcome");
    assert_eq!(read_lang("es")["pages.home.welcome"], "Bienvenido");
    assert_eq!(read_lang("fr")["pages.home.welcome"], "Bienvenue");

    http.assert_sent_count(1);
    http.assert_sent(|request| {
        request.data()["messages"][0]["content"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("from en into multiple languages: es, fr"))
    });
}

#[laravel::test(app = create)]
async fn the_file_is_written_the_way_php_writes_it(app: Application) {
    page("{{ text('a.b', 'It\\'s a/b é') }}");

    let _http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "a.b": { "en": "x", "es": "x", "fr": "x" } })),
    );

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful();

    let content = std::fs::read_to_string(common::base().join("lang/en.json")).expect("a file");

    assert_eq!(
        content, "{\n    \"a.b\": \"It's a/b é\"\n}",
        "four spaces, nothing escaped, no newline at the end"
    );

    let written = std::fs::read_to_string(common::base().join("lang/es.json")).expect("a file");

    assert!(!written.ends_with('\n'));
}

#[laravel::test(app = create)]
async fn without_write_nothing_is_saved_but_the_translator_is_called(app: Application) {
    page("{{ text('save', 'Save') }}");

    let http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "save": { "en": "Save", "es": "Guardar", "fr": "Enregistrer" } })),
    );

    app.command("laratext:scan --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("Run with --write to save changes for es.");

    assert!(!exists("lang/es.json"));

    http.assert_sent_count(1);
}

#[laravel::test(app = create)]
async fn drifted_keys_are_retranslated_by_default(app: Application) {
    lang(
        "en",
        json!({ "pages.home.welcome": "Welcome", "pages.about.title": "About Us" }),
    );
    lang(
        "es",
        json!({ "pages.home.welcome": "Bienvenido", "pages.about.title": "Acerca de nosotros" }),
    );
    lang(
        "fr",
        json!({ "pages.home.welcome": "Bienvenue", "pages.about.title": "À propos" }),
    );

    page("{{ text('pages.home.welcome', 'Welcome to our site') }}\n{{ text('pages.about.title', 'About Us') }}");

    let http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "pages.home.welcome": { "en": "Welcome to our site", "es": "Bienvenido a nuestro sitio", "fr": "Bienvenue sur notre site" } })),
    );

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("Found 2 unique keys.")
        .assert_error_output_contains("1 key(s) will be retranslated because their source text changed:")
        .assert_output_contains("   • pages.home.welcome")
        .assert_output_contains("       old: \"Welcome\"")
        .assert_output_contains("       new: \"Welcome to our site\"");

    assert_eq!(read_lang("en")["pages.home.welcome"], "Welcome to our site");
    assert_eq!(read_lang("es")["pages.home.welcome"], "Bienvenido a nuestro sitio");
    assert_eq!(
        read_lang("es")["pages.about.title"],
        "Acerca de nosotros",
        "the unchanged translation stays"
    );

    http.assert_sent_count(1);
    http.assert_sent(|request| {
        request.data()["messages"][1]["content"]
            .as_str()
            .is_some_and(|texts| !texts.contains("About Us"))
    });
}

#[laravel::test(app = create)]
async fn only_missing_warns_about_drift_and_calls_nothing(app: Application) {
    lang("en", json!({ "pages.home.welcome": "Welcome" }));
    lang("es", json!({ "pages.home.welcome": "Bienvenido" }));
    lang("fr", json!({ "pages.home.welcome": "Bienvenue" }));

    page("{{ text('pages.home.welcome', 'Welcome to our site') }}");

    let http = client::fake();

    app.command("laratext:scan --write --only-missing --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("1 key(s) have an updated source text but stale translations in es, fr:")
        .assert_error_output_contains("Drop --only-missing to retranslate them, or edit the JSON files manually.")
        .assert_error_output_contains("No new keys to translate.");

    assert_eq!(read_lang("es")["pages.home.welcome"], "Bienvenido");

    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn unchanged_keys_are_not_retranslated(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save" }));
    }

    page("{{ text('save', 'Save') }}");

    let http = client::fake();

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("No new keys to translate.");

    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn a_key_alone_is_written_with_the_text_made_from_it(app: Application) {
    page("{{ text('pages.contact_us') }}\n{{ text('hello_mate') }}");

    let http = client::fake().with(
        "api.openai.com/*",
        openai(json!({
            "pages.contact_us": { "en": "Contact Us", "es": "Contáctanos", "fr": "Contactez-nous" },
            "hello_mate": { "en": "Hello Mate", "es": "Hola amigo", "fr": "Salut mon pote" },
        })),
    );

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful();

    assert_eq!(read_lang("en")["pages.contact_us"], "Contact Us");
    assert_eq!(read_lang("es")["hello_mate"], "Hola amigo");

    http.assert_sent(|request| {
        request.data()["messages"][1]["content"]
            .as_str()
            .is_some_and(|texts| texts.contains("\"hello_mate\": \"Hello Mate\""))
    });
}

#[laravel::test(app = create)]
async fn resync_retranslates_every_key_from_scratch(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save", "cancel": "Cancel" }));
    }

    page("{{ text('save', 'Save') }}\n{{ text('cancel', 'Cancel') }}");

    let http = client::fake().with(
        "api.openai.com/*",
        openai(json!({
            "save": { "en": "Save", "es": "Guardar", "fr": "Enregistrer" },
            "cancel": { "en": "Cancel", "es": "Cancelar", "fr": "Annuler" },
        })),
    );

    app.command("laratext:scan --write --resync --translator=openai")
        .await
        .assert_successful();

    assert_eq!(read_lang("es")["save"], "Guardar");
    assert_eq!(read_lang("fr")["cancel"], "Annuler");

    http.assert_sent_count(1);
}

#[laravel::test(app = create)]
async fn a_scan_with_nothing_to_do_says_so(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("No new keys to translate.");
}

#[laravel::test(app = create)]
async fn no_keys_at_all_is_reported(app: Application) {
    app.command("laratext:scan --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("No translation keys found.");
}

#[laravel::test(app = create)]
async fn orphan_keys_are_listed_without_prune(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save", "gone.from.code": "Gone" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("1 key(s) found in lang files but no longer in code:")
        .assert_output_contains("   • gone.from.code")
        .assert_error_output_contains("Run with --prune --write to remove them.");

    assert!(read_lang("es").get("gone.from.code").is_some());
}

#[laravel::test(app = create)]
async fn prune_lists_orphans_but_does_not_remove_them_without_write(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save", "gone.from.code": "Gone" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --prune --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("Run with --write to actually remove them.");

    assert!(read_lang("es").get("gone.from.code").is_some());
}

#[laravel::test(app = create)]
async fn prune_with_write_removes_orphans_from_every_language(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save", "gone.from.code": "Gone" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --write --prune --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 1 orphan key(s).");

    for locale in ["en", "es", "fr"] {
        assert!(read_lang(locale).get("gone.from.code").is_none(), "{locale}");
        assert_eq!(read_lang(locale)["save"], "Save");
    }
}

#[laravel::test(app = create)]
async fn new_drifted_and_orphan_keys_are_handled_in_a_single_run(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "drifted": "Old", "orphan": "Gone", "kept": "Kept" }));
    }

    page("{{ text('drifted', 'New text') }}\n{{ text('kept', 'Kept') }}\n{{ text('brand_new', 'Brand new') }}");

    let http = client::fake().with(
        "api.openai.com/*",
        openai(json!({
            "brand_new": { "en": "Brand new", "es": "Nuevo", "fr": "Nouveau" },
            "drifted": { "en": "New text", "es": "Texto nuevo", "fr": "Nouveau texte" },
        })),
    );

    app.command("laratext:scan --write --prune --translator=openai")
        .await
        .assert_successful();

    let es = read_lang("es");

    assert_eq!(es["brand_new"], "Nuevo");
    assert_eq!(es["drifted"], "Texto nuevo");
    assert_eq!(es["kept"], "Kept");
    assert!(es.get("orphan").is_none());

    http.assert_sent_count(1);
}

#[laravel::test(app = create)]
async fn a_key_in_the_single_argument_form_is_not_an_orphan(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "pages.contact_us": "Contact Us" }));
    }

    page("{{ text('pages.contact_us') }}");

    app.command("laratext:scan --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_missing("no longer in code");
}

#[laravel::test(app = create)]
async fn a_single_language_is_scanned_with_lang(app: Application) {
    page("{{ text('save', 'Save') }}");

    let http = client::fake().with("api.openai.com/*", openai(json!({ "save": { "es": "Guardar" } })));

    app.command("laratext:scan --write --lang=es --translator=openai")
        .await
        .assert_successful();

    assert_eq!(read_lang("es")["save"], "Guardar");
    assert!(!exists("lang/fr.json"));

    http.assert_sent(|request| {
        request.data()["messages"][0]["content"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("into multiple languages: es."))
    });
}

#[laravel::test(app = create)]
async fn diff_shows_what_is_added(app: Application) {
    page("{{ text('save', 'Save') }}");

    let _http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "save": { "en": "Save", "es": "Guardar", "fr": "Enregistrer" } })),
    );

    app.command("laratext:scan --diff --translator=openai")
        .await
        .assert_successful()
        .assert_error_output_contains("Diff for es:")
        .assert_output_contains("+ \"save\": \"Guardar\"");
}

#[laravel::test(app = create)]
async fn a_dry_run_never_calls_the_translator_and_never_writes(app: Application) {
    page("{{ text('save', 'Save') }}");

    let http = client::fake();

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_error_output_contains("Dry run, nothing was written and the translator was not called.")
        .assert_output_contains("   1 new key(s)")
        .assert_error_output_contains("1 key(s) would be sent to the translator.")
        .assert_output_contains("+ save: Save");

    http.assert_nothing_sent();

    assert!(!exists("lang/es.json"));
}

#[laravel::test(app = create)]
async fn a_dry_run_reports_nothing_to_do_when_everything_is_translated(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("   0 new key(s)")
        .assert_error_output_contains("Nothing would be sent to the translator.");
}

#[laravel::test(app = create)]
async fn a_dry_run_separates_drift_from_new_keys(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Store" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("   0 new key(s)")
        .assert_output_contains("   1 key(s) with a changed source text, 1 of them would be retranslated")
        .assert_output_contains("~ save: Save");

    app.command("laratext:scan --dry --only-missing")
        .await
        .assert_successful()
        .assert_output_contains("   1 key(s) with a changed source text, 0 of them would be retranslated")
        .assert_error_output_contains("Nothing would be sent to the translator.");
}

#[laravel::test(app = create)]
async fn a_dry_run_reports_orphans(app: Application) {
    for locale in ["en", "es", "fr"] {
        lang(locale, json!({ "save": "Save", "gone.from.code": "Gone" }));
    }

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("   1 orphan key(s) in the language files");
}

fn spanish_app() -> Application {
    configure().with_env("APP_LOCALE", "es").create()
}

#[laravel::test(app = spanish_app)]
async fn without_a_source_locale_the_application_locale_is_compared(app: Application) {
    lang("en", json!({ "save": "Save" }));
    lang("es", json!({ "save": "Guardar" }));
    lang("fr", json!({ "save": "Enregistrer" }));

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("1 key(s) with a changed source text");
}

fn english_sources_app() -> Application {
    configure()
        .with_env("APP_LOCALE", "es")
        .with_config(|config, _| {
            config.section_mut::<laratext::TextsConfig>().source_locale = Some("en".to_owned());
        })
        .create()
}

#[laravel::test(app = english_sources_app)]
async fn the_source_locale_is_compared_when_it_is_set(app: Application) {
    lang("en", json!({ "save": "Save" }));
    lang("es", json!({ "save": "Guardar" }));
    lang("fr", json!({ "save": "Enregistrer" }));

    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("0 key(s) with a changed source text")
        .assert_error_output_contains("Nothing would be sent to the translator.");

    page("{{ text('save', 'Save changes') }}");

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("1 key(s) with a changed source text");
}

#[laravel::test(app = shouting)]
async fn a_translator_of_your_own_is_picked_by_name(app: Application) {
    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --write --translator=shout")
        .await
        .assert_successful();

    assert_eq!(read_lang("es")["save"], "es:SAVE");
    assert_eq!(read_lang("fr")["save"], "fr:SAVE");
    assert_eq!(read_lang("en")["save"], "en:SAVE");
}

fn shouting_by_default() -> Application {
    configure_with(LaratextServiceProvider::new().translator("shout", || Shout))
        .with_config(|config, _| config.section_mut::<laratext::TextsConfig>().default_translator = "shout".to_owned())
        .create()
}

#[laravel::test(app = shouting_by_default)]
async fn the_default_translator_is_the_one_in_the_configuration(app: Application) {
    page("{{ text('save', 'Save') }}");

    let http = client::fake();

    app.command("laratext:scan --write").await.assert_successful();

    assert_eq!(read_lang("fr")["save"], "fr:SAVE");

    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn an_unknown_translator_is_refused_with_the_list_of_the_known_ones(app: Application) {
    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --write --translator=nope")
        .await
        .assert_failed()
        .assert_error_output_contains(
            "Unknown translator [nope]. Registered translators: openai, claude, google, translatorio.",
        );

    assert!(!exists("lang/es.json"));
}

fn bare() -> Application {
    configure_with(LaratextServiceProvider::new().with_translators(Translators::empty()))
        .with_config(|config, _| config.section_mut::<laratext::TextsConfig>().default_translator = String::new())
        .create()
}

#[laravel::test(app = bare)]
async fn with_no_translator_the_source_text_is_copied_into_every_language(app: Application) {
    page("{{ text('save', 'Save') }}");

    let http = client::fake();

    app.command("laratext:scan --write").await.assert_successful();

    for locale in ["en", "es", "fr"] {
        assert_eq!(read_lang(locale)["save"], "Save", "{locale}");
    }

    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn a_failing_translator_stops_the_scan_with_its_message(app: Application) {
    page("{{ text('save', 'Save') }}");

    let http = client::fake();

    app.command("laratext:scan --write --translator=translatorio")
        .await
        .assert_failed()
        .assert_error_output_contains("TRANSLATORIO_API_KEY");

    assert!(!exists("lang/es.json"));

    http.assert_nothing_sent();
}

fn scripted() -> Application {
    with_texts(|config| config.scan.scripts.paths = vec!["resources/js".to_owned()])
}

#[laravel::test(app = scripted)]
async fn scripts_are_scanned_and_the_unreadable_calls_reported(app: Application) {
    put(
        "resources/js/Pages/Home.jsx",
        "export default function Home() {\n  const text = useText();\n  return <p title={text('home.title', \"L'Andorra\")}>{text(label, 'Unread')}</p>;\n}",
    );
    put("resources/js/Pages/Home.d.ts", "text('types.only', 'Skipped');");

    let http = client::fake();

    app.command("laratext:scan --dry")
        .await
        .assert_successful()
        .assert_output_contains("+ home.title: L'Andorra")
        .assert_error_output_contains("1 call(s) in scripts could not be read")
        .assert_output_contains("Pages/Home.jsx:3")
        .assert_output_missing("types.only");

    http.assert_nothing_sent();

    app.command("laratext:scan --write --lang=en --translator=openai")
        .await
        .assert_successful();

    assert_eq!(read_lang("en")["home.title"], "L'Andorra");
}

#[laravel::test(app = create)]
async fn a_locked_key_survives_the_scan(app: Application) {
    lang("en", json!({ "save": "Save" }));
    lang("es", json!({ "save": "Guardar cambios" }));
    lang("fr", json!({ "save": "Sauvegarder" }));

    page("{{ text('save', 'Save changes') }}");

    TranslationLocks::lock("es", &["save".to_owned()]).expect("a lock");

    let _http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "save": { "en": "Save changes", "es": "Guardar", "fr": "Enregistrer" } })),
    );

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_output_contains("🔒 es: 1 key(s) kept as they are, they are locked.");

    assert_eq!(
        read_lang("es")["save"],
        "Guardar cambios",
        "the locked Spanish key must be untouched"
    );
    assert_eq!(
        read_lang("fr")["save"],
        "Enregistrer",
        "French is not locked, so it is retranslated"
    );
}

#[laravel::test(app = create)]
async fn without_a_lock_the_correction_is_overwritten(app: Application) {
    lang("en", json!({ "save": "Save" }));
    lang("es", json!({ "save": "Guardar cambios" }));
    lang("fr", json!({ "save": "Sauvegarder" }));

    page("{{ text('save', 'Save changes') }}");

    let _http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "save": { "en": "Save changes", "es": "Guardar", "fr": "Enregistrer" } })),
    );

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful();

    assert_eq!(
        read_lang("es")["save"],
        "Guardar",
        "this is the behaviour locks exist to prevent"
    );
}

#[laravel::test(app = create)]
async fn a_locked_key_is_not_pruned(app: Application) {
    lang(
        "es",
        json!({ "save": "Guardar cambios", "gone.from.code": "Ya no se usa" }),
    );

    page("{{ text('save', 'Save changes') }}");

    TranslationLocks::lock("es", &["gone.from.code".to_owned()]).expect("a lock");

    let _http = client::fake().with(
        "api.openai.com/*",
        openai(json!({ "save": { "en": "Save changes", "es": "Guardar", "fr": "Enregistrer" } })),
    );

    app.command("laratext:scan --write --prune --translator=openai")
        .await
        .assert_successful();

    assert!(
        read_lang("es").get("gone.from.code").is_some(),
        "a locked key must survive --prune"
    );
}

#[laravel::test(app = create)]
async fn a_key_locked_everywhere_is_never_sent_to_the_translator(app: Application) {
    lang("en", json!({ "save": "Save" }));
    lang("es", json!({ "save": "Guardar cambios" }));
    lang("fr", json!({ "save": "Sauvegarder" }));

    page("{{ text('save', 'Save changes') }}");

    for locale in ["en", "es", "fr"] {
        TranslationLocks::lock(locale, &["save".to_owned()]).expect("a lock");
    }

    let http = client::fake();

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_successful()
        .assert_output_contains("🔒 1 key(s) not sent to the translator, they are locked in every language.");

    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn a_language_file_that_is_not_json_is_never_overwritten(app: Application) {
    put("lang/es.json", "{ not json");
    page("{{ text('save', 'Save') }}");

    app.command("laratext:scan --write --translator=openai")
        .await
        .assert_failed()
        .assert_error_output_contains("is not a valid language file");

    assert_eq!(
        std::fs::read_to_string(common::base().join("lang/es.json")).expect("a file"),
        "{ not json"
    );
}

#[laravel::test(app = create)]
async fn the_lock_command_needs_a_key_or_all(app: Application) {
    app.command("laratext:lock")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Specify a key or use --all.");

    app.command("laratext:lock save --all")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Use either a key or --all, not both.");
}

#[laravel::test(app = create)]
async fn the_lock_command_locks_a_key_in_every_language_or_one(app: Application) {
    app.command("laratext:lock save")
        .await
        .assert_successful()
        .assert_error_output_contains("es: 1 key(s) locked, 0 already were.");

    assert!(TranslationLocks::is_locked("es", "save"));
    assert!(TranslationLocks::is_locked("fr", "save"));

    app.command("laratext:lock cancel --lang=es").await.assert_successful();

    assert!(TranslationLocks::is_locked("es", "cancel"));
    assert!(!TranslationLocks::is_locked("fr", "cancel"));

    app.command("laratext:lock save --lang=es")
        .await
        .assert_successful()
        .assert_error_output_contains("es: 0 key(s) locked, 1 already were.");
}

#[laravel::test(app = create)]
async fn the_lock_command_with_all_locks_the_current_keys(app: Application) {
    lang("es", json!({ "save": "Guardar", "cancel": "Cancelar" }));

    app.command("laratext:lock --all --lang=es").await.assert_successful();

    assert!(TranslationLocks::is_locked("es", "save"));
    assert!(TranslationLocks::is_locked("es", "cancel"));
    assert!(!TranslationLocks::is_locked("es", "added_later"));

    app.command("laratext:lock --all --lang=fr")
        .await
        .assert_successful()
        .assert_output_contains("fr: nothing to lock.");
}

#[laravel::test(app = create)]
async fn the_unlock_command_needs_a_key_or_all(app: Application) {
    app.command("laratext:unlock")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Specify a key or use --all.");
}

#[laravel::test(app = create)]
async fn the_unlock_command_removes_a_key(app: Application) {
    TranslationLocks::lock("es", &["save".to_owned()]).expect("a lock");

    app.command("laratext:unlock save --lang=es")
        .await
        .assert_successful()
        .assert_error_output_contains("es: 1 key(s) unlocked.");

    assert!(!TranslationLocks::is_locked("es", "save"));
    assert!(
        !exists("lang/.locked/es.json"),
        "the file disappears when nothing is left"
    );
}

#[laravel::test(app = create)]
async fn unlock_all_asks_for_confirmation(app: Application) {
    TranslationLocks::lock("es", &["save".to_owned()]).expect("a lock");

    app.command("laratext:unlock --all --lang=es")
        .expects_confirmation(
            "This unlocks 1 key(s) in es. The next scan may overwrite them. Continue?",
            false,
        )
        .await
        .assert_successful()
        .assert_error_output_contains("Nothing was unlocked.");

    assert!(TranslationLocks::is_locked("es", "save"));

    app.command("laratext:unlock --all --lang=es")
        .expects_confirmation(
            "This unlocks 1 key(s) in es. The next scan may overwrite them. Continue?",
            true,
        )
        .await
        .assert_successful();

    assert!(!TranslationLocks::is_locked("es", "save"));
}

#[laravel::test(app = create)]
async fn unlock_all_skips_the_question_with_force(app: Application) {
    TranslationLocks::lock("es", &["save".to_owned(), "cancel".to_owned()]).expect("locks");

    app.command("laratext:unlock --all --lang=es --force")
        .await
        .assert_successful();

    assert!(TranslationLocks::all("es").is_empty());
}

#[laravel::test(app = create)]
async fn make_translator_writes_a_stub(app: Application) {
    app.command("make:translator BeautifulTranslator")
        .await
        .assert_successful()
        .assert_error_output_contains("Translator created successfully at:");

    let stub = std::fs::read_to_string(common::base().join("src/translators/beautiful_translator.rs")).expect("a stub");

    assert!(stub.contains("pub struct BeautifulTranslator;"));
    assert!(stub.contains("impl Translator for BeautifulTranslator"));
    assert!(stub.contains("`to`, the source language `from` included"));

    app.command("make:translator BeautifulTranslator")
        .await
        .assert_failed()
        .assert_error_output_contains("Translator already exists!");

    app.command("make:translator lowercase")
        .await
        .assert_failed()
        .assert_error_output_contains("The name must be a valid type name (StudlyCase).");
}

#[laravel::test(app = create)]
async fn publish_copies_the_javascript_module(app: Application) {
    app.command("laratext:publish")
        .await
        .assert_successful()
        .assert_error_output_contains("15 file(s) written to resources/js/vendor/laratext.");

    assert!(exists("resources/js/vendor/laratext/index.js"));
    assert!(exists("resources/js/vendor/laratext/inertia/react.js"));

    app.command("laratext:publish")
        .await
        .assert_successful()
        .assert_error_output_contains("0 file(s) written");

    app.command("laratext:publish --force --to=resources/js/laratext")
        .await
        .assert_successful();

    assert!(exists("resources/js/laratext/plural.js"));
}
