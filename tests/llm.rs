mod common;

use std::sync::Arc;

use laratext::{ClaudeTranslator, ModelOverride, OpenAiTranslator, TextsConfig, Translator};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Waits, languages, texts, with_texts};

fn openai_answer(content: Value, finish: &str) -> Value {
    json!({ "choices": [{ "finish_reason": finish, "message": { "content": content.to_string() } }] })
}

fn claude_answer(content: Value, stop: &str) -> Value {
    json!({ "stop_reason": stop, "content": [{ "type": "text", "text": content.to_string() }] })
}

fn models(config: &mut TextsConfig) {
    config.models.insert(
        "reasoner".to_owned(),
        ModelOverride::new()
            .max_output_tokens(128_000)
            .temperature(false)
            .json("schema")
            .reasoning(true)
            .reasoning_effort("minimal"),
    );
    config.models.insert(
        "classic".to_owned(),
        ModelOverride::new()
            .max_output_tokens(16_384)
            .temperature(true)
            .json("object")
            .reasoning(false),
    );
    config.models.insert(
        "claude-small".to_owned(),
        ModelOverride::new().max_output_tokens(2048).temperature(false),
    );
}

fn app(model: &'static str) -> Application {
    with_texts(move |config| {
        models(config);
        config.openai.model = model.to_owned();
        config.openai.api_key = Some("sk-test".to_owned());
        config.openai.retries = 2;
    })
}

fn claude_app(model: &'static str) -> Application {
    with_texts(move |config| {
        models(config);
        config.claude.model = model.to_owned();
        config.claude.api_key = Some("ant-test".to_owned());
        config.claude.retries = 2;
    })
}

#[laravel::test]
async fn openai_translates_a_text_into_several_languages() {
    app("gpt-5.4-nano")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                openai_answer(json!({ "es": "Hola mundo", "fr": "Bonjour le monde" }), "stop"),
            );

            let result = OpenAiTranslator::new()
                .translate("Hello world", "en", &languages(["es", "fr"]))
                .await
                .expect("a translation");

            assert_eq!(result["es"], "Hola mundo");
            assert_eq!(result["fr"], "Bonjour le monde");

            http.assert_sent(|request| {
                request.url() == "https://api.openai.com/v1/chat/completions"
                    && request.has_header("authorization", "Bearer sk-test")
            });
        })
        .await;
}

#[laravel::test]
async fn openai_translates_many_texts_into_several_languages() {
    app("gpt-5.4-nano")
        .scope(async || {
            let _http = client::fake().with(
                "api.openai.com/*",
                openai_answer(
                    json!({
                        "key1": { "es": "Hola", "fr": "Salut" },
                        "key2": { "es": "Mundo", "fr": "Monde" },
                    }),
                    "stop",
                ),
            );

            let result = OpenAiTranslator::new()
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
        })
        .await;
}

#[laravel::test]
async fn the_default_model_is_asked_for_what_it_takes() {
    app("gpt-5.4-nano")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                openai_answer(json!({ "save": { "es": "Guardar" } }), "stop"),
            );

            OpenAiTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            http.assert_sent(|request| {
                let body = request.data();

                body["model"] == "gpt-5.4-nano"
                    && body["messages"][0]["role"] == "system"
                    && body["messages"][1]["role"] == "user"
                    && body["max_completion_tokens"] == 4096
                    && body.get("temperature").is_none()
                    && body["reasoning_effort"] == "none"
                    && body["response_format"]["type"] == "json_schema"
                    && body["response_format"]["json_schema"]["name"] == "translations"
                    && body["response_format"]["json_schema"]["strict"] == true
            });

            // The user message is the texts as pretty printed JSON, as PHP encodes them.
            http.assert_sent(|request| request.data()["messages"][1]["content"] == "{\n    \"save\": \"Save\"\n}");
        })
        .await;
}

#[laravel::test]
async fn a_reasoning_model_gets_no_temperature_its_effort_and_a_strict_schema() {
    app("reasoner-1")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                openai_answer(json!({ "save": { "es": "Guardar" } }), "stop"),
            );

            OpenAiTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            http.assert_sent(|request| {
                let body = request.data();
                let schema = &body["response_format"]["json_schema"]["schema"];

                body.get("temperature").is_none()
                    && body["reasoning_effort"] == "minimal"
                    && body["max_completion_tokens"] == 4096 + 25_000
                    && body["response_format"]["type"] == "json_schema"
                    && schema["required"] == json!(["save"])
                    && schema["additionalProperties"] == false
                    && schema["properties"]["save"]["required"] == json!(["es"])
                    && schema["properties"]["save"]["properties"]["es"] == json!({ "type": "string" })
            });
        })
        .await;
}

#[laravel::test]
async fn a_configured_effort_overrides_the_models_own() {
    let app = with_texts(|config| {
        models(config);
        config.openai.model = "reasoner-1".to_owned();
        config.openai.reasoning_effort = Some("high".to_owned());
    });

    app.scope(async || {
        let http = client::fake().with(
            "api.openai.com/*",
            openai_answer(json!({ "save": { "es": "Guardar" } }), "stop"),
        );

        OpenAiTranslator::new()
            .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
            .await
            .expect("translations");

        http.assert_sent(|request| request.data()["reasoning_effort"] == "high");
    })
    .await;
}

#[laravel::test]
async fn a_classic_model_keeps_temperature_zero_and_plain_json_mode() {
    app("classic-2")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                openai_answer(json!({ "save": { "es": "Guardar" } }), "stop"),
            );

            OpenAiTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            http.assert_sent(|request| {
                let body = request.data();

                body["temperature"] == 0
                    && body["response_format"] == json!({ "type": "json_object" })
                    && body.get("reasoning_effort").is_none()
            });
        })
        .await;
}

#[laravel::test]
async fn regional_codes_are_written_under_the_code_asked_for() {
    app("classic-2")
        .scope(async || {
            let _http = client::fake().with(
                "api.openai.com/*",
                openai_answer(
                    json!({
                        "welcome": { "pt-BR": "Bem-vindo", "zh": "欢迎" },
                        "nav": { "home": { "pt-BR": "Início", "zh": "首页" } },
                    }),
                    "stop",
                ),
            );

            let result = OpenAiTranslator::new()
                .translate_many(
                    &texts([("welcome", "Welcome"), ("nav.home", "Home")]),
                    "en",
                    &languages(["pt_BR", "zh_CN"]),
                )
                .await
                .expect("translations");

            assert_eq!(result["welcome"]["pt_BR"], "Bem-vindo");
            assert_eq!(result["welcome"]["zh_CN"], "欢迎");
            assert_eq!(
                result["nav.home"]["pt_BR"], "Início",
                "a key the model nested is read back"
            );
            assert_eq!(result["nav.home"]["zh_CN"], "首页");
        })
        .await;
}

#[laravel::test]
async fn an_openai_answer_cut_short_splits_the_batch() {
    app("classic-2")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                client::sequence()
                    .push(openai_answer(
                        json!({ "a": { "es": "Un" }, "b": { "es": "Do" } }),
                        "length",
                    ))
                    .push(openai_answer(json!({ "a": { "es": "Uno" } }), "stop"))
                    .push(openai_answer(json!({ "b": { "es": "Dos" } }), "stop")),
            );

            let result = OpenAiTranslator::new()
                .batch_translate(&texts([("a", "One"), ("b", "Two")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert_eq!(result["a"]["es"], "Uno");
            assert_eq!(result["b"]["es"], "Dos");

            http.assert_sent_count(3);
        })
        .await;
}

#[laravel::test]
async fn translate_many_skips_a_batch_cut_short_instead_of_splitting_it() {
    app("classic-2")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                openai_answer(json!({ "a": { "es": "Un" } }), "length"),
            );

            let result = OpenAiTranslator::new()
                .translate_many(&texts([("a", "One")]), "en", &languages(["es"]))
                .await
                .expect("an empty result");

            assert!(result.is_empty());

            http.assert_sent_count(1);
        })
        .await;
}

#[laravel::test]
async fn a_refused_request_is_reported_and_not_sent_again() {
    app("classic-2")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                client::response()
                    .status(400)
                    .json(json!({ "error": { "message": "Unsupported parameter: 'temperature'" } })),
            );

            let result = OpenAiTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("an empty result");

            assert!(result.is_empty());

            http.assert_sent_count(1);
        })
        .await;
}

#[laravel::test]
async fn a_busy_api_is_asked_again_after_a_wait() {
    app("classic-2")
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with(
                "api.openai.com/*",
                client::sequence()
                    .push(
                        client::response()
                            .status(429)
                            .json(json!({ "error": { "message": "Slow down" } })),
                    )
                    .push(openai_answer(json!({ "save": { "es": "Guardar" } }), "stop")),
            );

            let result = OpenAiTranslator::new()
                .with_sleeper(waits.clone())
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert_eq!(result["save"]["es"], "Guardar");
            assert_eq!(waits.recorded(), [0.5], "min(8, 2 ** attempt) quarters of a second");

            http.assert_sent_count(2);
        })
        .await;
}

#[laravel::test]
async fn an_answer_that_is_not_json_is_asked_again_up_to_the_attempts() {
    app("classic-2")
        .scope(async || {
            let http = client::fake().with(
                "api.openai.com/*",
                json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "not json" } }] }),
            );

            let result = OpenAiTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("an empty result");

            assert!(result.is_empty());

            http.assert_sent_count(2);
        })
        .await;
}

#[laravel::test]
async fn the_context_goes_into_the_prompt_of_both_models() {
    let app = with_texts(|config| {
        config.context = "A real estate CRM. Never translate Inmoqueen.".to_owned();
        config.openai.api_key = Some("sk".to_owned());
        config.claude.api_key = Some("ant".to_owned());
    });

    app.scope(async || {
        let http = client::fake()
            .with("api.openai.com/*", openai_answer(json!({ "save": { "es": "Guardar" } }), "stop"))
            .with("api.anthropic.com/*", claude_answer(json!({ "save": { "es": "Guardar" } }), "end_turn"));

        OpenAiTranslator::new()
            .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
            .await
            .expect("translations");
        ClaudeTranslator::new()
            .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
            .await
            .expect("translations");

        http.assert_sent(|request| {
            request.url().contains("openai")
                && request.data()["messages"][0]["content"]
                    .as_str()
                    .is_some_and(|prompt| {
                        prompt.ends_with(
                            " Context about this application, provided by its developers: A real estate CRM. Never translate Inmoqueen.",
                        )
                    })
        });
        http.assert_sent(|request| {
            request.url().contains("anthropic")
                && request.data()["system"][0]["text"]
                    .as_str()
                    .is_some_and(|prompt| prompt.contains("Never translate Inmoqueen."))
        });
    })
    .await;
}

#[laravel::test]
async fn no_context_is_sent_when_none_is_configured_or_it_is_only_whitespace() {
    let app = with_texts(|config| config.context = "   \n  ".to_owned());

    app.scope(async || {
        let http = client::fake().with(
            "api.openai.com/*",
            openai_answer(json!({ "save": { "es": "Guardar" } }), "stop"),
        );

        OpenAiTranslator::new()
            .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
            .await
            .expect("translations");

        http.assert_sent(|request| {
            !request.data()["messages"][0]["content"]
                .as_str()
                .unwrap_or_default()
                .contains("Context about this application")
        });
    })
    .await;
}

#[laravel::test]
async fn claude_translates_a_text_with_its_headers_and_a_cached_system_prompt() {
    claude_app("claude-haiku-4-5")
        .scope(async || {
            let http = client::fake().with(
                "api.anthropic.com/*",
                claude_answer(json!({ "es": "Hola mundo", "fr": "Bonjour le monde" }), "end_turn"),
            );

            let result = ClaudeTranslator::new()
                .translate("Hello world", "en", &languages(["es", "fr"]))
                .await
                .expect("a translation");

            assert_eq!(result["es"], "Hola mundo");
            assert_eq!(result["fr"], "Bonjour le monde");

            http.assert_sent(|request| {
                let body = request.data();

                request.url() == "https://api.anthropic.com/v1/messages"
                    && request.has_header("x-api-key", "ant-test")
                    && request.has_header("anthropic-version", "2023-06-01")
                    && body["model"] == "claude-haiku-4-5"
                    && body["max_tokens"] == 4096
                    && body["temperature"] == 0
                    && body["system"][0]["type"] == "text"
                    && body["system"][0]["cache_control"]["type"] == "ephemeral"
                    && body["messages"] == json!([{ "role": "user", "content": "Hello world" }])
            });
        })
        .await;
}

#[laravel::test]
async fn claude_translates_many_texts() {
    claude_app("claude-haiku-4-5")
        .scope(async || {
            let _http = client::fake().with(
                "api.anthropic.com/*",
                claude_answer(
                    json!({ "key1": { "es": "Hola", "fr": "Salut" }, "key2": { "es": "Mundo", "fr": "Monde" } }),
                    "end_turn",
                ),
            );

            let result = ClaudeTranslator::new()
                .translate_many(
                    &texts([("key1", "Hello"), ("key2", "World")]),
                    "en",
                    &languages(["es", "fr"]),
                )
                .await
                .expect("translations");

            assert_eq!(result["key1"]["fr"], "Salut");
            assert_eq!(result["key2"]["es"], "Mundo");
        })
        .await;
}

#[laravel::test]
async fn claude_strips_the_markdown_fences_around_its_answer() {
    claude_app("claude-haiku-4-5")
        .scope(async || {
            let _http = client::fake().with(
                "api.anthropic.com/*",
                json!({ "stop_reason": "end_turn", "content": [{ "type": "text", "text": "```json\n{\"es\": \"Hola\"}\n```" }] }),
            );

            let result = ClaudeTranslator::new()
                .translate("Hello", "en", &languages(["es"]))
                .await
                .expect("a translation");

            assert_eq!(result["es"], "Hola");
        })
        .await;
}

#[laravel::test]
async fn claude_is_asked_within_its_model_limit_and_without_a_refused_temperature() {
    claude_app("claude-small-1")
        .scope(async || {
            let http = client::fake().with(
                "api.anthropic.com/*",
                claude_answer(json!({ "save": { "es": "Guardar" } }), "end_turn"),
            );

            ClaudeTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            http.assert_sent(|request| {
                request.data()["max_tokens"] == 2048 && request.data().get("temperature").is_none()
            });
        })
        .await;
}

#[laravel::test]
async fn a_claude_model_that_thinks_first_is_read_from_its_text_block() {
    claude_app("claude-haiku-5-5")
        .scope(async || {
            let http = client::fake().with(
                "api.anthropic.com/*",
                json!({
                    "stop_reason": "end_turn",
                    "content": [
                        { "type": "thinking", "thinking": "Translating one key into Spanish.", "signature": "x" },
                        { "type": "text", "text": json!({ "save": { "es": "Guardar" } }).to_string() },
                    ],
                }),
            );

            let result = ClaudeTranslator::new()
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert_eq!(result["save"]["es"], "Guardar");

            http.assert_sent(|request| request.data()["max_tokens"] == 4096 + 16_000);
        })
        .await;
}

#[laravel::test]
async fn a_claude_answer_cut_short_splits_the_batch_and_the_source_language_is_never_sent() {
    claude_app("claude-haiku-4-5")
        .scope(async || {
            let http = client::fake().with(
                "api.anthropic.com/*",
                client::sequence()
                    .push(claude_answer(json!({ "a": { "es": "Un" } }), "max_tokens"))
                    .push(claude_answer(json!({ "a": { "es": "Uno" } }), "end_turn"))
                    .push(claude_answer(json!({ "b": { "es": "Dos" } }), "end_turn")),
            );

            let result = ClaudeTranslator::new()
                .batch_translate(&texts([("a", "One"), ("b", "Two")]), "en", &languages(["en", "es"]))
                .await
                .expect("translations");

            assert_eq!(result["a"]["en"], "One");
            assert_eq!(result["a"]["es"], "Uno");
            assert_eq!(result["b"]["en"], "Two");
            assert_eq!(result["b"]["es"], "Dos");

            http.assert_sent_count(3);
            http.assert_not_sent(|request| {
                request.data()["system"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("en,")
            });
        })
        .await;
}

#[laravel::test]
async fn claude_asks_again_when_it_is_overloaded() {
    claude_app("claude-haiku-4-5")
        .scope(async || {
            let waits = Arc::new(Waits::default());
            let http = client::fake().with(
                "api.anthropic.com/*",
                client::sequence()
                    .push(
                        client::response()
                            .status(529)
                            .json(json!({ "error": { "message": "Overloaded" } })),
                    )
                    .push(claude_answer(json!({ "save": { "es": "Guardar" } }), "end_turn")),
            );

            let result = ClaudeTranslator::new()
                .with_sleeper(waits.clone())
                .translate_many(&texts([("save", "Save")]), "en", &languages(["es"]))
                .await
                .expect("translations");

            assert_eq!(result["save"]["es"], "Guardar");
            assert_eq!(waits.recorded(), [0.5]);

            http.assert_sent_count(2);
        })
        .await;
}
