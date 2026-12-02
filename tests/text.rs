mod common;

use laralocale::with_locale;
use laratext::{Replace, ReplaceValue, Text, TextsConfig, replace, text};
use laravel::testing::prelude::*;
use serde_json::json;

use common::{create, lang};

#[laravel::test(app = create)]
async fn a_missing_key_returns_its_source_text(app: Application) {
    app.scope(async || {
        assert_eq!(text("non.existent.key", "Default Value"), "Default Value");
        assert_eq!(text!("non.existent.key", "Default Value"), "Default Value");
    })
    .await;
}

#[laravel::test(app = create)]
async fn the_translation_of_the_current_locale_wins(app: Application) {
    app.scope(async || {
        lang("en", json!({ "pages.home.welcome": "Welcome!" }));
        lang("es", json!({ "pages.home.welcome": "¡Bienvenido!" }));

        assert_eq!(text("pages.home.welcome", "Default"), "Welcome!");

        let spanish = with_locale("es", async { text("pages.home.welcome", "Default") }).await;

        assert_eq!(spanish, "¡Bienvenido!");
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_given_locale_wins_over_the_current_one(app: Application) {
    app.scope(async || {
        lang("fr", json!({ "save": "Enregistrer" }));

        assert_eq!(text!("save", "Save", Replace::new(), "fr"), "Enregistrer");
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_key_missing_in_the_locale_falls_back_to_the_fallback_locale(app: Application) {
    app.scope(async || {
        lang("en", json!({ "only.en": "Only English" }));
        lang("es", json!({}));

        let spanish = with_locale("es", async { text("only.en", "Source") }).await;

        assert_eq!(spanish, "Only English", "the fallback locale is en");
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_regional_locale_falls_back_to_its_language_before_the_fallback_locale(app: Application) {
    app.scope(async || {
        lang("en", json!({ "hello": "Hello" }));
        lang("pt", json!({ "hello": "Ola" }));
        lang("pt_BR", json!({}));

        let brazilian = with_locale("pt_BR", async { text("hello", "Source") }).await;

        assert_eq!(brazilian, "Ola");
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_key_in_no_file_returns_the_source_text_in_any_locale(app: Application) {
    app.scope(async || {
        let french = with_locale("fr", async { text("nowhere", "Source text") }).await;

        assert_eq!(french, "Source text");
    })
    .await;
}

#[laravel::test(app = create)]
async fn an_empty_line_counts_as_missing(app: Application) {
    app.scope(async || {
        lang("en", json!({ "empty": "", "zero": "0", "same": "same" }));

        assert_eq!(text("empty", "Source"), "Source");
        assert_eq!(text("zero", "Source"), "Source");
        assert_eq!(text("same", "Source"), "Source", "a line equal to its key is missing");
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_key_alone_makes_its_text(app: Application) {
    app.scope(async || {
        assert_eq!(text!("hello_mate"), "Hello Mate");
        assert_eq!(text!("welcome_back"), "Welcome Back");
        assert_eq!(text!("user.first_name"), "First Name");
        assert_eq!(text!("pages.contact_us"), "Contact Us");
    })
    .await;
}

#[laravel::test(app = create)]
async fn placeholders_are_replaced_in_the_source_text_and_in_a_translation(app: Application) {
    app.scope(async || {
        assert_eq!(
            text!("welcome.user", "Welcome, :name!", replace! { name => "John" }),
            "Welcome, John!"
        );
        assert_eq!(text("welcome.user", "Welcome, :name!"), "Welcome, :name!");

        lang("en", json!({ "pages.home.welcome": "Hi, :name!" }));

        assert_eq!(
            text!("pages.home.welcome", "Fallback :name", replace! { name => "Edu" }),
            "Hi, Edu!"
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn the_capitalised_forms_and_the_longest_placeholder_are_replaced(app: Application) {
    app.scope(async || {
        assert_eq!(
            text!(
                "missing.greeting",
                "Hola :name, :Name, :NAME",
                replace! { name => "ana" }
            ),
            "Hola ana, Ana, ANA"
        );
        assert_eq!(
            text!(
                "missing.names",
                ":name / :name_full",
                replace! { name => "Ana", name_full => "Ana López" }
            ),
            "Ana / Ana López"
        );
        assert_eq!(
            text!(
                "count",
                ":count items[:nothing]",
                replace! { count => 3, nothing => None::<&str> }
            ),
            "3 items[]"
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_closure_wraps_a_tag(app: Application) {
    app.scope(async || {
        let replace = Replace::new().with(
            "link",
            ReplaceValue::callback(|inner| format!("<a href=\"/terms\">{inner}</a>")),
        );

        assert_eq!(
            text!("missing.terms", "Read the <link>terms</link>", replace),
            "Read the <a href=\"/terms\">terms</a>"
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_count_without_forms_is_just_a_replacement(app: Application) {
    app.scope(async || {
        assert_eq!(
            text!("items", "You have :count items", replace! { count => 5 }),
            "You have 5 items"
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn it_chooses_the_form_from_the_source_text(app: Application) {
    app.scope(async || {
        let line = "One item|You have :count items";

        assert_eq!(text!("items", line, replace! { count => 1 }), "One item");
        assert_eq!(text!("items", line, replace! { count => 5 }), "You have 5 items");
        assert_eq!(text!("items", line, replace! { count => 0 }), "You have 0 items");
    })
    .await;
}

#[laravel::test(app = create)]
async fn it_chooses_the_form_from_the_language_file(app: Application) {
    app.scope(async || {
        lang("es", json!({ "items": "Un artículo|Tienes :count artículos" }));

        let (one, five) = with_locale("es", async {
            (
                text!("items", "One item|:count items", replace! { count => 1 }),
                text!("items", "One item|:count items", replace! { count => 5 }),
            )
        })
        .await;

        assert_eq!(one, "Un artículo");
        assert_eq!(five, "Tienes 5 artículos");
    })
    .await;
}

#[laravel::test(app = create)]
async fn it_supports_explicit_ranges(app: Application) {
    app.scope(async || {
        let line = "{0} No items|[1,19] You have :count items|[20,*] You have plenty";

        assert_eq!(text!("items", line, replace! { count => 0 }), "No items");
        assert_eq!(text!("items", line, replace! { count => 7 }), "You have 7 items");
        assert_eq!(text!("items", line, replace! { count => 50 }), "You have plenty");
    })
    .await;
}

#[laravel::test(app = create)]
async fn it_supports_languages_with_three_forms(app: Application) {
    app.scope(async || {
        lang("ru", json!({ "apples": "яблоко|яблока|яблок" }));

        let forms = with_locale("ru", async {
            [1, 3, 20].map(|count| text!("apples", "apple|apples", replace! { count => count }))
        })
        .await;

        assert_eq!(forms, ["яблоко", "яблока", "яблок"]);
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_pipe_without_a_numeric_count_is_left_alone(app: Application) {
    app.scope(async || {
        assert_eq!(text("shortcut", "Ctrl|Alt"), "Ctrl|Alt");
        assert_eq!(text!("shortcut", "Ctrl|Alt", replace! { count => "many" }), "Ctrl|Alt");
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_replaced_value_containing_a_pipe_is_not_a_plural(app: Application) {
    app.scope(async || {
        lang("en", json!({ "shortcut": "Press :keys" }));

        assert_eq!(
            text!("shortcut", "Press :keys", replace! { keys => "Ctrl|Alt", count => 2 }),
            "Press Ctrl|Alt"
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_numeric_string_count_chooses_the_form(app: Application) {
    app.scope(async || {
        assert_eq!(text!("items", "One|Many :count", replace! { count => "1" }), "One");
        assert_eq!(text!("items", "One|Many :count", replace! { count => "4" }), "Many 4");
    })
    .await;
}

#[test]
fn the_default_configuration_is_the_php_one() {
    let config = TextsConfig::default();

    assert_eq!(config.default_translator, "openai");
    assert_eq!(config.openai.model, "gpt-5.4-nano");
    assert_eq!(config.openai.timeout, 60);
    assert_eq!(config.openai.retries, 3);
    assert_eq!(config.openai.max_output_tokens, 4096);
    assert_eq!(config.openai.reasoning_effort, None);
    assert_eq!(config.claude.model, "claude-haiku-4-5");
    assert_eq!(config.claude.timeout, 60);
    assert_eq!(config.claude.retries, 3);
    assert_eq!(config.claude.max_tokens, 4096);
    assert_eq!(config.google.timeout, 20);
    assert_eq!(config.google.retries, 3);
    assert_eq!(config.translatorio.url, "https://translatorio.com");
    assert_eq!(config.translatorio.format, "auto");
    assert_eq!(config.translatorio.timeout, 180);
    assert_eq!(config.translatorio.retries, 3);
    assert_eq!(config.languages.keys().collect::<Vec<_>>(), ["en", "es", "fr"]);
    assert_eq!(config.languages["es"], "Spanish");
    assert_eq!(config.context, "");
    assert_eq!(config.source_locale, None);
    assert!(config.models.is_empty());
    assert!(config.scan.scripts.paths.is_empty());
    assert_eq!(
        config.scan.scripts.extensions,
        ["js", "jsx", "ts", "tsx", "vue", "svelte"]
    );
    assert_eq!(config.scan.scripts.functions, ["text", "$text"]);
}

#[laravel::test]
async fn the_environment_sets_the_keys_and_the_models() {
    let app = common::configure()
        .with_envs([
            ("OPENAI_API_KEY", "sk-test"),
            ("OPENAI_MODEL", "gpt-4o"),
            ("ANTHROPIC_API_KEY", "ant-test"),
            ("ANTHROPIC_MODEL", "claude-opus-4-6"),
            ("GOOGLE_TRANSLATOR_API_KEY", "g-test"),
            ("TRANSLATORIO_API_KEY", "tr-test"),
            ("TRANSLATORIO_URL", "https://translatorio.test"),
            ("TRANSLATORIO_FORMALITY", "formal"),
        ])
        .create();

    let config = app.config().section::<TextsConfig>().clone();

    assert_eq!(config.openai.api_key.as_deref(), Some("sk-test"));
    assert_eq!(config.openai.model, "gpt-4o");
    assert_eq!(config.claude.api_key.as_deref(), Some("ant-test"));
    assert_eq!(config.claude.model, "claude-opus-4-6");
    assert_eq!(config.google.api_key.as_deref(), Some("g-test"));
    assert_eq!(config.translatorio.api_key.as_deref(), Some("tr-test"));
    assert_eq!(config.translatorio.url, "https://translatorio.test");
    assert_eq!(config.translatorio.formality.as_deref(), Some("formal"));
}

fn frontend_files() {
    lang(
        "es",
        json!({
            "header": "Cabecera",
            "header.search": "Buscar",
            "headers.other": "Otra",
            "cart.total": "Total: :amount",
            "cart.evil": "</script><script>alert(1)</script>",
            "cart.not_a_string": 5,
        }),
    );
    lang("fr", json!({ "header.search": "Chercher" }));
}

#[laravel::test(app = create)]
async fn frontend_returns_the_keys_under_a_prefix_in_the_current_locale(app: Application) {
    app.scope(async || {
        frontend_files();

        let payload = with_locale("es", async { Text::frontend("header", None) }).await;

        assert_eq!(payload.locale, "es");
        assert_eq!(
            payload.lines.into_iter().collect::<Vec<_>>(),
            [
                ("header".to_owned(), "Cabecera".to_owned()),
                ("header.search".to_owned(), "Buscar".to_owned())
            ]
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn frontend_takes_several_prefixes_another_locale_or_everything(app: Application) {
    app.scope(async || {
        frontend_files();

        let french = Text::frontend(["header", "cart"], Some("fr"));

        assert_eq!(french.locale, "fr");
        assert_eq!(french.lines.len(), 1);
        assert_eq!(french.lines["header.search"], "Chercher");

        assert_eq!(Text::frontend("*", Some("es")).lines.len(), 5, "only the strings");
        assert!(Text::frontend("missing", Some("es")).lines.is_empty());
        assert_eq!(Text::frontend(vec!["cart".to_owned()], Some("es")).lines.len(), 2);
    })
    .await;
}

#[laravel::test(app = create)]
async fn the_script_tag_holds_json_a_translation_cannot_break_out_of(app: Application) {
    app.scope(async || {
        frontend_files();

        let html = Text::script("cart", Some("es")).into_string();

        assert!(html.starts_with("<script type=\"application/json\" data-laratext>"));
        assert_eq!(html.matches("</script>").count(), 1);

        let json = &html["<script type=\"application/json\" data-laratext>".len()..html.len() - "</script>".len()];

        assert_eq!(
            serde_json::from_str::<serde_json::Value>(json).expect("JSON"),
            json!({
                "locale": "es",
                "lines": { "cart.total": "Total: :amount", "cart.evil": "</script><script>alert(1)</script>" },
            })
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn an_empty_list_prints_an_object(app: Application) {
    app.scope(async || {
        frontend_files();

        assert!(
            Text::script("missing", Some("es"))
                .into_string()
                .contains("\"lines\":{}")
        );
    })
    .await;
}

#[laravel::test(app = create)]
async fn a_rewritten_language_file_is_read_again(app: Application) {
    app.scope(async || {
        lang("en", json!({ "k": "First" }));

        assert_eq!(text("k", "Source"), "First");

        lang("en", json!({ "k": "Second version" }));

        assert_eq!(text("k", "Source"), "Second version");

        std::fs::remove_file(common::base().join("lang/en.json")).expect("removed");

        assert_eq!(text("k", "Source"), "Source");
    })
    .await;
}
