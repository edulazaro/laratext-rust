mod common;

use std::sync::{Arc, Mutex};

use laratext::{GoogleTranslator, TranslateError, Translator, TranslatorioTranslator};
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Waits, languages, texts, with_texts};

fn google() -> Application {
    with_texts(|config| {
        config.google.api_key = Some("g-key".to_owned());
        config.google.retries = 2;
    })
}

/// A Google that translates "Hello" and "World" into Spanish and French.
fn google_fake() -> impl Fn(&Request) -> Value {
    |request: &Request| {
        let data = request.data();
        let target = data["target"].as_str().unwrap_or_default().to_owned();

        let translations: Vec<Value> = data["q"]
            .as_array()
            .map(|texts| {
                texts
                    .iter()
                    .map(|text| {
                        let translated = match (target.as_str(), text.as_str().unwrap_or_default()) {
                            ("es", "Hello") => "Hola",
                            ("es", "World") => "Mundo",
                            ("fr", "Hello") => "Salut",
                            ("fr", "World") => "Monde",
                            ("es", "Hello world") => "Hola mundo",
                            ("fr", "Hello world") => "Bonjour le monde",
                            _ => "Unknown",
                        };

                        json!({ "translatedText": translated })
                    })
                    .collect()
            })
            .unwrap_or_default();

        json!({ "data": { "translations": translations } })
    }
}

#[laravel::test]
async fn google_translates_a_text_into_several_languages() {
    google()
        .scope(async || {
            let http = client::fake().with("translation.googleapis.com/*", google_fake());

            let result = GoogleTranslator::new()
                .translate("Hello world", "en", &languages(["es", "fr"]))
                .await
                .expect("a translation");

            assert_eq!(result["es"], "Hola mundo");
            assert_eq!(result["fr"], "Bonjour le monde");

            http.assert_sent_count(2);
            http.assert_sent(|request| {
                let body = request.data();

                request.url() == "https://translation.googleapis.com/language/translate/v2"
                    && body["q"] == json!(["Hello world"])
                    && body["source"] == "en"
                    && body["target"] == "es"
                    && body["format"] == "text"
                    && body["key"] == "g-key"
            });
        })
        .await;
}

#[laravel::test]
async fn google_translates_many_texts_with_one_request_per_language() {
    google()
        .scope(async || {
            let http = client::fake().with("translation.googleapis.com/*", google_fake());

            let result = GoogleTranslator::new()
                .translate_many(
                    &texts([("key1", "Hello"), ("key2", "World")]),
                    "en",
                    &languages(["es", "fr"]),
                )
                .await
                .expect("translations");

            assert_eq!(result["key1"]["es"], "Hola");
            assert_eq!(result["key1"]["fr"], "Salut");
            assert_eq!(result["key2"]["es"], "Mundo");
            assert_eq!(result["key2"]["fr"], "Monde");

            http.assert_sent_count(2);
        })
        .await;
}

#[laravel::test]
async fn google_never_sends_the_source_language_and_writes_regional_codes_under_the_code_asked_for() {
    google()
        .scope(async || {
            let http = client::fake().with(
                "translation.googleapis.com/*",
                |_: &Request| json!({ "data": { "translations": [{ "translatedText": "Olá" }] } }),
            );

            let result = GoogleTranslator::new()
                .translate_many(&texts([("hi", "Hello")]), "en_GB", &languages(["en", "en_GB", "pt_BR"]))
                .await
                .expect("translations");

            assert_eq!(result["hi"]["en_GB"], "Hello");
            assert_eq!(result["hi"]["pt_BR"], "Olá");
            assert_eq!(
                result["hi"]["en"], "Olá",
                "en and en_GB are different languages, so en is sent"
            );

            http.assert_sent_count(2);
            http.assert_sent(|request| request.data()["target"] == "pt-BR" && request.data()["source"] == "en");
        })
        .await;
}

#[laravel::test]
async fn google_asks_again_with_the_base_language_when_it_does_not_know_the_regional_one() {
    google()
        .scope(async || {
            let http = client::fake().with(
                "translation.googleapis.com/*",
                client::sequence()
                    .push(
                        client::response()
                            .status(400)
                            .json(json!({ "error": { "message": "Invalid Value" } })),
                    )
                    .push(json!({ "data": { "translations": [{ "translatedText": "Hello" }] } })),
            );

            let result = GoogleTranslator::new()
                .translate_many(&texts([("hi", "Hola")]), "es", &languages(["en_GB"]))
                .await
                .expect("translations");

            assert_eq!(result["hi"]["en_GB"], "Hello");

            http.assert_sent_count(2);
            http.assert_sent(|request| request.data()["target"] == "en-GB");
            http.assert_sent(|request| request.data()["target"] == "en");
        })
        .await;
}

#[laravel::test]
async fn google_leaves_out_a_language_it_refuses_and_keeps_the_others() {
    google()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translation.googleapis.com/*", |request: &Request| {
                if request.data()["target"] == "fr" {
                    client::response()
                        .status(403)
                        .json(json!({ "error": { "message": "Forbidden" } }))
                } else {
                    client::response().json(json!({ "data": { "translations": [{ "translatedText": "Hola" }] } }))
                }
            });

            let result = GoogleTranslator::new()
                .with_sleeper(waits.clone())
                .translate_many(&texts([("hi", "Hello")]), "en", &languages(["es", "fr"]))
                .await
                .expect("translations");

            assert_eq!(result["hi"].len(), 1);
            assert_eq!(result["hi"]["es"], "Hola");
            assert!(waits.recorded().is_empty(), "a 403 is not retried");

            http.assert_sent_count(2);
        })
        .await;
}

#[laravel::test]
async fn google_retries_a_rate_limit_and_a_server_error_with_a_wait() {
    with_texts(|config| config.google.retries = 3)
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with(
                "translation.googleapis.com/*",
                client::sequence()
                    .push(429)
                    .push(503)
                    .push(json!({ "data": { "translations": [{ "translatedText": "Hola" }] } })),
            );

            let result = GoogleTranslator::new()
                .with_sleeper(waits.clone())
                .translate_many(&texts([("hi", "Hello")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert_eq!(result["hi"]["es"], "Hola");
            assert_eq!(waits.recorded(), [0.5, 1.0]);

            http.assert_sent_count(3);
        })
        .await;
}

fn translatorio() -> Application {
    with_texts(|config| {
        config.translatorio.api_key = Some("tr_test_key".to_owned());
        config.translatorio.url = "https://translatorio.test".to_owned();
        config.translatorio.retries = 1;
    })
}

fn translator(waits: &Arc<Waits>) -> TranslatorioTranslator {
    TranslatorioTranslator::new().with_sleeper(waits.clone())
}

/// An answer shaped like `/v1/translate`'s, built from what was sent, with the language codes as
/// Translatorio reads them: `pt_BR` becomes `pt-BR`, `zh_CN` becomes `zh`.
fn api(request: &Request) -> Value {
    let data = request.data();

    let codes: Vec<String> = data["targets"]
        .as_array()
        .map(|targets| {
            targets
                .iter()
                .map(|code| {
                    let code = code.as_str().unwrap_or_default();

                    match code.replace('_', "-").to_lowercase().as_str() {
                        "pt-br" => "pt-BR".to_owned(),
                        "zh-cn" => "zh".to_owned(),
                        "zh-tw" => "zh-TW".to_owned(),
                        other => other.to_owned(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let results: Vec<Value> = data["texts"]
        .as_array()
        .map(|texts| {
            texts
                .iter()
                .enumerate()
                .map(|(index, text)| {
                    let translations: serde_json::Map<String, Value> = codes
                        .iter()
                        .map(|code| {
                            (
                                code.clone(),
                                json!(format!("{code}:{}", text.as_str().unwrap_or_default())),
                            )
                        })
                        .collect();

                    json!({ "index": index, "translations": translations, "intact": true })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({ "id": "tr_1", "targets": codes, "results": results, "intact": true })
}

fn out_of_credits() -> client::FakeResponse {
    client::response()
        .status(402)
        .json(json!({ "error": { "code": "quota_exhausted", "message": "Out of credits." } }))
}

#[laravel::test]
async fn translatorio_translates_one_text_into_several_languages() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", api);

            let result = translator(&waits)
                .translate("Hello :name", "en", &languages(["es", "fr"]))
                .await
                .expect("a translation");

            assert_eq!(result["es"], "es:Hello :name");
            assert_eq!(result["fr"], "fr:Hello :name");

            http.assert_sent(|request| {
                request.url() == "https://translatorio.test/api/v1/translate"
                    && request.has_header("authorization", "Bearer tr_test_key")
                    && request.header("idempotency-key").is_some()
                    && request.has_header("accept", "application/json")
                    && request.data()["source"] == "en"
                    && request.data()["targets"] == json!(["es", "fr"])
                    && request.data()["format"] == "text"
            });
        })
        .await;
}

#[laravel::test]
async fn translatorio_maps_a_batch_back_to_its_keys() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", api);

            let result = translator(&waits)
                .translate_many(
                    &texts([("nav.home", "Home"), ("items.0.name", "First")]),
                    "en",
                    &languages(["es"]),
                )
                .await
                .expect("translations");

            assert_eq!(result["nav.home"]["es"], "es:Home");
            assert_eq!(result["items.0.name"]["es"], "es:First");

            http.assert_sent_count(1);
        })
        .await;
}

#[laravel::test]
async fn translatorio_gives_laravel_locale_codes_back_under_the_same_code() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let _http = client::fake().with("translatorio.test/*", api);

            let result = translator(&waits)
                .translate_many(
                    &texts([("cart.empty", "Empty")]),
                    "en",
                    &languages(["pt_BR", "zh_CN", "zh_TW"]),
                )
                .await
                .expect("translations");

            assert_eq!(result["cart.empty"]["pt_BR"], "pt-BR:Empty");
            assert_eq!(result["cart.empty"]["zh_CN"], "zh:Empty");
            assert_eq!(result["cart.empty"]["zh_TW"], "zh-TW:Empty");
        })
        .await;
}

#[laravel::test]
async fn translatorio_answers_the_source_language_with_the_text_and_never_sends_it() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", api);

            let result = translator(&waits)
                .translate_many(&texts([("save", "Save")]), "en", &languages(["en", "es"]))
                .await
                .expect("translations");

            assert_eq!(result["save"]["en"], "Save");
            assert_eq!(result["save"]["es"], "es:Save");

            http.assert_sent(|request| request.data()["targets"] == json!(["es"]));

            let only_source = translator(&waits)
                .translate("Save", "en", &languages(["en"]))
                .await
                .expect("a translation");

            assert_eq!(only_source["en"], "Save");

            http.assert_sent_count(1);
        })
        .await;
}

#[laravel::test]
async fn translatorio_sends_more_than_twenty_languages_in_several_calls() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", api);
            let many = languages([
                "es", "fr", "de", "it", "pt", "nl", "sv", "da", "fi", "pl", "cs", "sk", "hu", "ro", "bg", "el", "tr",
                "ru", "uk", "ja", "ko", "ar",
            ]);

            let result = translator(&waits)
                .translate("Hi", "en", &many)
                .await
                .expect("a translation");

            assert_eq!(result.keys().cloned().collect::<Vec<_>>(), many);

            http.assert_sent_count(2);
            http.assert_sent(|request| {
                request.data()["targets"]
                    .as_array()
                    .is_some_and(|targets| targets.len() == 20)
            });
            http.assert_sent(|request| request.data()["targets"] == json!(["ko", "ar"]));
        })
        .await;
}

#[laravel::test]
async fn translatorio_sends_texts_with_html_as_html_and_the_rest_as_text() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", api);

            let result = translator(&waits)
                .translate_many(
                    &texts([("terms", "Read the <a href=\":url\">terms</a>"), ("save", "Save")]),
                    "en",
                    &languages(["es"]),
                )
                .await
                .expect("translations");

            assert_eq!(result["terms"]["es"], "es:Read the <a href=\":url\">terms</a>");
            assert_eq!(result["save"]["es"], "es:Save");

            http.assert_sent(|request| {
                request.data()["format"] == "html"
                    && request.data()["texts"] == json!(["Read the <a href=\":url\">terms</a>"])
            });
            http.assert_sent(|request| {
                request.data()["format"] == "text" && request.data()["texts"] == json!(["Save"])
            });
        })
        .await;
}

#[laravel::test]
async fn a_format_set_by_hand_is_used_for_every_text() {
    with_texts(|config| {
        config.translatorio.api_key = Some("tr_test_key".to_owned());
        config.translatorio.url = "https://translatorio.test".to_owned();
        config.translatorio.format = "text".to_owned();
    })
    .scope(async || {
        let waits = Arc::new(Waits::default());
        let http = client::fake().with("translatorio.test/*", api);

        translator(&waits)
            .translate_many(
                &texts([("terms", "Read the <a href=\"#\">terms</a>"), ("save", "Save")]),
                "en",
                &languages(["es"]),
            )
            .await
            .expect("translations");

        http.assert_sent_count(1);
        http.assert_sent(|request| request.data()["format"] == "text");
    })
    .await;
}

#[laravel::test]
async fn translatorio_sends_the_context_glossary_formality_and_effort() {
    with_texts(|config| {
        config.context = "A shop for cyclists.".to_owned();
        config.translatorio.api_key = Some("tr_test_key".to_owned());
        config.translatorio.url = "https://translatorio.test".to_owned();
        config.translatorio.glossary = Some("shop".to_owned());
        config.translatorio.formality = Some("informal".to_owned());
        config.translatorio.effort = Some("high".to_owned());
    })
    .scope(async || {
        let waits = Arc::new(Waits::default());
        let http = client::fake().with("translatorio.test/*", api);

        translator(&waits)
            .translate("Cart", "en", &languages(["es"]))
            .await
            .expect("a translation");

        http.assert_sent(|request| {
            let body = request.data();

            body["context"] == "A shop for cyclists."
                && body["glossary"] == "shop"
                && body["formality"] == "informal"
                && body["effort"] == "high"
        });
    })
    .await;
}

#[laravel::test]
async fn translatorio_leaves_out_what_is_not_set() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", api);

            translator(&waits)
                .translate("Cart", "en", &languages(["es"]))
                .await
                .expect("a translation");

            http.assert_sent(|request| {
                let body = request.data();

                ["context", "glossary", "formality", "effort"]
                    .iter()
                    .all(|key| body.get(key).is_none())
            });
        })
        .await;
}

#[laravel::test]
async fn a_context_longer_than_a_call_takes_is_cut_to_it() {
    with_texts(|config| {
        config.context = "a".repeat(30_005);
        config.translatorio.api_key = Some("tr_test_key".to_owned());
        config.translatorio.url = "https://translatorio.test".to_owned();
    })
    .scope(async || {
        let waits = Arc::new(Waits::default());
        let http = client::fake().with("translatorio.test/*", api);

        translator(&waits)
            .translate("Cart", "en", &languages(["es"]))
            .await
            .expect("a translation");

        http.assert_sent(|request| {
            request.data()["context"]
                .as_str()
                .is_some_and(|context| context.chars().count() == 30_000)
        });
    })
    .await;
}

#[laravel::test]
async fn out_of_credits_on_the_first_batch_stops_the_scan_and_is_not_retried() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with("translatorio.test/*", |_: &Request| out_of_credits());

            let error = translator(&waits)
                .translate_many(&texts([("hello", "Hello")]), "en", &languages(["es"]))
                .await
                .expect_err("a 402 must not be read as a translation");

            assert!(error.to_string().contains("Out of credits."));
            assert_eq!(error.code(), 402);

            http.assert_sent_count(1);
        })
        .await;
}

#[laravel::test]
async fn out_of_credits_later_keeps_what_was_translated_and_sends_nothing_more() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with(
                "translatorio.test/*",
                client::sequence()
                    .push(json!({ "results": [{ "index": 0, "translations": { "es": "Hola" } }] }))
                    .push(out_of_credits()),
            );

            let translator = translator(&waits);

            let first = translator
                .translate_many(&texts([("hello", "Hello")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert_eq!(first["hello"]["es"], "Hola");
            assert!(
                translator
                    .translate_many(&texts([("bye", "Bye")]), "en", &languages(["es"]))
                    .await
                    .expect("nothing")
                    .is_empty()
            );
            assert!(
                translator
                    .translate_many(&texts([("thanks", "Thanks")]), "en", &languages(["es"]))
                    .await
                    .expect("nothing")
                    .is_empty()
            );

            http.assert_sent_count(2);
        })
        .await;
}

#[laravel::test]
async fn a_failed_batch_after_a_good_one_is_skipped_not_fatal() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with(
                "translatorio.test/*",
                client::sequence()
                    .push(json!({ "results": [{ "index": 0, "translations": { "es": "Hola" } }] }))
                    .push(
                        client::response()
                            .status(422)
                            .json(json!({ "error": { "code": "invalid_request", "message": "Too long." } })),
                    ),
            );

            let translator = translator(&waits);

            translator
                .translate_many(&texts([("hello", "Hello")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert!(
                translator
                    .translate_many(&texts([("long", "Long")]), "en", &languages(["es"]))
                    .await
                    .expect("skipped")
                    .is_empty()
            );

            http.assert_sent_count(2);
        })
        .await;
}

#[laravel::test]
async fn a_server_error_is_retried_with_the_same_idempotency_key() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let keys: Arc<Mutex<Vec<String>>> = Arc::default();
            let seen = keys.clone();
            let calls = Arc::new(Mutex::new(0));

            let _http = client::fake().with("translatorio.test/*", move |request: &Request| {
                seen.lock()
                    .expect("keys")
                    .push(request.header("idempotency-key").unwrap_or_default().to_owned());

                let mut calls = calls.lock().expect("calls");

                *calls += 1;

                if *calls == 1 {
                    client::response()
                        .status(503)
                        .json(json!({ "error": { "message": "busy" } }))
                } else {
                    client::response().json(json!({ "results": [{ "index": 0, "translations": { "es": "Hola" } }] }))
                }
            });

            let result = translator(&waits)
                .translate("Hello", "en", &languages(["es"]))
                .await
                .expect("a translation");

            assert_eq!(result["es"], "Hola");

            let keys = keys.lock().expect("keys").clone();

            assert_eq!(keys.len(), 2);
            assert!(!keys[0].is_empty());
            assert_eq!(keys[0], keys[1]);
            assert_eq!(waits.recorded(), [0.5]);
        })
        .await;
}

#[laravel::test]
async fn the_same_call_still_running_is_waited_for_as_the_api_asks() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let _http = client::fake().with(
                "translatorio.test/*",
                client::sequence()
                    .push(
                        client::response()
                            .status(409)
                            .header("retry-after", "1")
                            .json(json!({ "error": { "code": "idempotency_in_flight", "message": "Still running.", "retry_after": 1 } })),
                    )
                    .push(json!({ "results": [{ "index": 0, "translations": { "es": "Hola" } }] })),
            );

            let result = translator(&waits).translate("Hello", "en", &languages(["es"])).await.expect("a translation");

            assert_eq!(result["es"], "Hola");
            assert_eq!(waits.recorded(), [1.0]);
        })
        .await;
}

#[laravel::test]
async fn a_rate_limit_waits_what_the_api_says_up_to_a_limit() {
    with_texts(|config| {
        config.translatorio.api_key = Some("tr_test_key".to_owned());
        config.translatorio.url = "https://translatorio.test".to_owned();
        config.translatorio.retries = 2;
    })
    .scope(async || {
        let waits = Arc::new(Waits::default());
        let _http = client::fake().with(
            "translatorio.test/*",
            client::sequence()
                .push(
                    client::response()
                        .status(429)
                        .header("retry-after", "12")
                        .json(json!({ "error": { "code": "rate_limited", "retry_after": 12 } })),
                )
                .push(
                    client::response()
                        .status(429)
                        .json(json!({ "error": { "code": "rate_limited", "retry_after": 600 } })),
                )
                .push(json!({ "results": [{ "index": 0, "translations": { "es": "Hola" } }] })),
        );

        translator(&waits)
            .translate("Hello", "en", &languages(["es"]))
            .await
            .expect("a translation");

        assert_eq!(waits.recorded(), [12.0, 30.0]);
    })
    .await;
}

#[laravel::test]
async fn an_error_that_retrying_cannot_fix_is_not_retried() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with(
                "translatorio.test/*",
                client::response()
                    .status(422)
                    .json(json!({ "error": { "code": "idempotency_key_reused", "message": "Reused." } })),
            );

            let error = translator(&waits)
                .translate("Hello", "en", &languages(["es"]))
                .await
                .expect_err("a refusal");

            assert!(error.to_string().contains("Reused."));
            assert_eq!(error.code(), 422);

            http.assert_sent_count(1);
        })
        .await;
}

#[laravel::test]
async fn a_page_that_is_not_json_is_never_a_translation() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let _http = client::fake().with("translatorio.test/*", "<html>Login</html>");

            let error = translator(&waits)
                .translate("Hello", "en", &languages(["es"]))
                .await
                .expect_err("not a translation");

            assert!(matches!(error, TranslateError::Failed { code: 200, .. }));
        })
        .await;
}

#[laravel::test]
async fn translatorio_says_what_is_missing_without_a_key() {
    with_texts(|config| config.translatorio.api_key = None)
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake();

            let error = translator(&waits)
                .translate("Hello", "en", &languages(["es"]))
                .await
                .expect_err("no key");

            assert!(error.to_string().contains("TRANSLATORIO_API_KEY"));

            http.assert_nothing_sent();
        })
        .await;
}

#[laravel::test]
async fn translatorio_does_not_follow_a_redirect() {
    translatorio()
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let _http = client::fake().with(
                "translatorio.test/*",
                client::response()
                    .status(302)
                    .header("location", "https://elsewhere.test/login"),
            );

            let error = translator(&waits)
                .translate("Hello", "en", &languages(["es"]))
                .await
                .expect_err("a redirect");

            assert_eq!(error.code(), 302);
        })
        .await;
}
