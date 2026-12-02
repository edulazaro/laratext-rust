mod common;

use laratext::{Json, ModelLimits, ModelOverride};

use common::with_texts;

fn known(limits: &ModelLimits) -> (u64, bool, Json, bool, Option<&str>) {
    (
        limits.max_output_tokens,
        limits.temperature,
        limits.json,
        limits.reasoning,
        limits.reasoning_effort.as_deref(),
    )
}

#[laravel::test]
async fn the_longest_prefix_wins_and_a_dated_snapshot_finds_its_family() {
    with_texts(|config| {
        config.models.insert(
            "gpt-4".to_owned(),
            ModelOverride::new().max_output_tokens(8192).json("none"),
        );
        config.models.insert(
            "gpt-4o".to_owned(),
            ModelOverride::new()
                .max_output_tokens(16_384)
                .temperature(true)
                .json("schema"),
        );
    })
    .scope(async || {
        assert_eq!(
            ModelLimits::for_model("openai", "gpt-4o-2024-08-06").max_output_tokens,
            16_384
        );
        assert_eq!(ModelLimits::for_model("openai", "gpt-4o").json, Json::Schema);
        assert_eq!(ModelLimits::for_model("openai", "gpt-4-0613").max_output_tokens, 8192);
    })
    .await;
}

#[test]
fn a_model_in_no_row_gets_the_cautious_limits() {
    let limits = ModelLimits::for_model("openai", "some-model-nobody-has-heard-of");

    assert_eq!(known(&limits), (4096, false, Json::None, false, None));
    assert_eq!(
        known(&ModelLimits::for_model("claude", "mystery")),
        (4096, false, Json::None, false, None)
    );
}

#[laravel::test]
async fn a_project_row_corrects_the_package_and_fills_the_rest_from_the_cautious_defaults() {
    with_texts(|config| {
        config.models.insert(
            "gpt-9".to_owned(),
            ModelOverride::new()
                .max_output_tokens(200_000)
                .reasoning(true)
                .reasoning_effort("none"),
        );
    })
    .scope(async || {
        let limits = ModelLimits::for_model("openai", "gpt-9-turbo");

        assert_eq!(limits.max_output_tokens, 200_000);
        assert!(limits.reasoning);
        assert_eq!(limits.reasoning_effort.as_deref(), Some("none"));
        assert_eq!(
            limits.json,
            Json::None,
            "unspecified fields come from the cautious defaults"
        );
    })
    .await;
}

#[laravel::test]
async fn a_project_row_over_a_known_one_keeps_the_fields_it_does_not_name() {
    with_texts(|config| {
        config
            .models
            .insert("gpt-5.4".to_owned(), ModelOverride::new().max_output_tokens(64_000));
    })
    .scope(async || {
        let limits = ModelLimits::for_model("openai", "gpt-5.4-nano");

        assert_eq!(known(&limits), (64_000, false, Json::Schema, false, Some("none")));
    })
    .await;
}

#[test]
fn the_default_models_are_asked_only_for_what_they_take() {
    let nano = ModelLimits::for_model("openai", "gpt-5.4-nano");

    assert_eq!(known(&nano), (128_000, false, Json::Schema, false, Some("none")));

    let gpt5 = ModelLimits::for_model("openai", "gpt-5-mini");

    assert_eq!(
        (gpt5.reasoning_effort.as_deref(), gpt5.reasoning, gpt5.temperature),
        (Some("minimal"), true, false)
    );

    let astra = ModelLimits::for_model("openai", "gpt-6-astra");

    assert_eq!(astra.reasoning_effort.as_deref(), Some("low"));

    let haiku = ModelLimits::for_model("claude", "claude-haiku-4-5");

    assert_eq!(
        (haiku.max_output_tokens, haiku.temperature, haiku.reasoning),
        (64_000, true, false)
    );

    let opus = ModelLimits::for_model("claude", "claude-opus-5-5");

    assert_eq!(
        (opus.max_output_tokens, opus.temperature, opus.reasoning),
        (128_000, false, true)
    );
}

#[test]
fn a_newer_model_of_a_known_family_gets_no_parameter_it_might_refuse() {
    let next = ModelLimits::for_model("openai", "gpt-5.9");

    assert_eq!(
        (next.temperature, next.reasoning, next.reasoning_effort.as_deref()),
        (false, true, None)
    );

    assert!(!ModelLimits::for_model("claude", "claude-opus-7").temperature);
    assert_eq!(ModelLimits::for_model("openai", "gpt-7").json, Json::None);
}

#[laravel::test]
async fn an_unknown_json_mode_falls_back_to_none() {
    with_texts(|config| {
        config
            .models
            .insert("odd".to_owned(), ModelOverride::new().json("yaml"));
    })
    .scope(async || {
        assert_eq!(ModelLimits::for_model("openai", "odd-1").json, Json::None);
    })
    .await;
}
