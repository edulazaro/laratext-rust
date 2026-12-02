mod common;

use std::sync::Mutex;

use async_trait::async_trait;
use laratext::translator::estimated_output_tokens;
use laratext::{Texts, TranslateError, Translated, Translations, Translator};

use common::{languages, texts};

/// A translator that records every request and answers `[lang] text`, or is cut short for any
/// request with more estimated tokens than `truncate_above`.
struct Recording {
    limit: Option<usize>,
    truncate_above: Option<usize>,
    requests: Mutex<Vec<Request>>,
}

#[derive(Clone, Debug)]
struct Request {
    keys: Vec<String>,
    languages: Vec<String>,
    truncated: bool,
}

impl Recording {
    fn new(limit: Option<usize>, truncate_above: Option<usize>) -> Self {
        Self {
            limit,
            truncate_above,
            requests: Mutex::default(),
        }
    }

    fn requests(&self) -> Vec<Request> {
        self.requests.lock().expect("requests").clone()
    }
}

#[async_trait]
impl Translator for Recording {
    async fn translate(&self, _text: &str, _from: &str, _to: &[String]) -> Result<Translated, TranslateError> {
        Ok(Translated::new())
    }

    async fn translate_many(&self, texts: &Texts, _from: &str, to: &[String]) -> Result<Translations, TranslateError> {
        self.requests.lock().expect("requests").push(Request {
            keys: texts.keys().cloned().collect(),
            languages: to.to_vec(),
            truncated: false,
        });

        Ok(texts
            .iter()
            .map(|(key, text)| {
                (
                    key.clone(),
                    to.iter()
                        .map(|language| (language.clone(), format!("[{language}] {text}")))
                        .collect(),
                )
            })
            .collect())
    }

    async fn translate_batch(&self, texts: &Texts, from: &str, to: &[String]) -> Result<Translations, TranslateError> {
        if let Some(limit) = self.truncate_above {
            let tokens: usize = texts
                .iter()
                .map(|(key, text)| estimated_output_tokens(key, text, to.len()))
                .sum();

            if tokens > limit {
                self.requests.lock().expect("requests").push(Request {
                    keys: texts.keys().cloned().collect(),
                    languages: to.to_vec(),
                    truncated: true,
                });

                return Err(TranslateError::Truncated("cut".to_owned()));
            }
        }

        self.translate_many(texts, from, to).await
    }

    fn output_token_limit(&self) -> Option<usize> {
        self.limit
    }
}

#[tokio::test]
async fn without_a_limit_batches_are_cut_as_they_always_were() {
    let translator = Recording::new(None, None);

    let result = translator
        .batch_translate(&texts([("a", "One"), ("b", "Two")]), "en", &languages(["en", "es"]))
        .await
        .expect("translations");

    assert_eq!(translator.requests().len(), 1);
    assert_eq!(
        translator.requests()[0].languages,
        ["en", "es"],
        "the source language is still sent, as before"
    );
    assert_eq!(result["a"]["es"], "[es] One");
}

#[tokio::test]
async fn the_source_language_is_answered_with_the_source_and_never_sent() {
    let translator = Recording::new(Some(4096), None);

    let result = translator
        .batch_translate(&texts([("a", "One")]), "en", &languages(["en", "es", "pt_BR"]))
        .await
        .expect("translations");

    assert_eq!(translator.requests()[0].languages, ["es", "pt_BR"]);
    assert_eq!(result["a"]["en"], "One");
    assert_eq!(result["a"]["pt_BR"], "[pt_BR] One");
}

#[tokio::test]
async fn nothing_is_sent_when_the_only_target_is_the_source() {
    let translator = Recording::new(Some(4096), None);

    let result = translator
        .batch_translate(&texts([("a", "One")]), "en", &languages(["en"]))
        .await
        .expect("translations");

    assert_eq!(result["a"]["en"], "One");
    assert!(translator.requests().is_empty());
}

#[tokio::test]
async fn batches_follow_the_answer_they_produce_not_the_text_they_send() {
    let long = "word ".repeat(20);
    let all: Texts = (0..20).map(|i| (format!("key{i}"), long.clone())).collect();
    let languages = languages(["es", "fr", "de", "it", "pt", "nl", "pl", "sv", "da", "fi", "cs", "ro"]);
    let translator = Recording::new(Some(2000), None);

    let result = translator
        .batch_translate(&all, "en", &languages)
        .await
        .expect("translations");

    assert!(translator.requests().len() > 1);

    for request in translator.requests() {
        let tokens: usize = request
            .keys
            .iter()
            .map(|key| estimated_output_tokens(key, &all[key], request.languages.len()))
            .sum();

        assert!(tokens <= 1500, "each batch fits three quarters of the limit: {tokens}");
    }

    assert_eq!(result.len(), 20);
    assert_eq!(result["key19"].len(), 12);
}

#[tokio::test]
async fn no_batch_is_ever_larger_than_before() {
    let all: Texts = (1..=150).map(|i| (format!("k{i}"), "Hi".to_owned())).collect();
    let translator = Recording::new(Some(1_000_000), None);

    translator
        .batch_translate(&all, "en", &languages(["es"]))
        .await
        .expect("translations");

    for request in translator.requests() {
        assert!(request.keys.len() <= 100);
    }
}

#[tokio::test]
async fn languages_go_in_groups_when_one_text_into_all_of_them_would_not_fit() {
    let translator = Recording::new(Some(400), None);
    let languages = languages(["es", "fr", "de", "it", "pt", "nl"]);

    let result = translator
        .batch_translate(&texts([("long", &"x".repeat(120))]), "en", &languages)
        .await
        .expect("translations");

    assert!(translator.requests().len() > 1);

    let sent: Vec<String> = translator
        .requests()
        .into_iter()
        .flat_map(|request| request.languages)
        .collect();

    assert_eq!(sent, languages);
    assert_eq!(result["long"].len(), 6);
}

#[tokio::test]
async fn a_cut_short_answer_is_split_in_two_and_never_sent_again_whole() {
    let all = texts([
        ("a", &"x".repeat(100)),
        ("b", &"y".repeat(100)),
        ("c", &"z".repeat(100)),
        ("d", "Hi"),
    ]);
    let translator = Recording::new(Some(100_000), Some(200));

    let result = translator
        .batch_translate(&all, "en", &languages(["es"]))
        .await
        .expect("translations");

    assert_eq!(result.keys().cloned().collect::<Vec<_>>(), ["a", "b", "c", "d"]);

    let requests = translator.requests();

    assert!(requests[0].truncated);
    assert_eq!(requests[0].keys, ["a", "b", "c", "d"]);
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.keys == ["a", "b", "c", "d"])
            .count(),
        1,
        "the whole batch is sent once"
    );
}

#[tokio::test]
async fn a_single_text_cut_short_splits_its_languages_and_keeps_numeric_keys() {
    let translator = Recording::new(Some(100_000), Some(150));

    let result = translator
        .batch_translate(&texts([("404", &"x".repeat(60))]), "en", &languages(["es", "fr", "de"]))
        .await
        .expect("translations");

    assert_eq!(result.keys().cloned().collect::<Vec<_>>(), ["404"]);
    assert_eq!(result["404"].keys().cloned().collect::<Vec<_>>(), ["es", "fr", "de"]);
}

#[tokio::test]
async fn a_text_that_never_fits_is_skipped_and_the_rest_kept() {
    let translator = Recording::new(Some(100_000), Some(50));

    let result = translator
        .batch_translate(
            &texts([("huge", &"x".repeat(400)), ("ok", "Hi")]),
            "en",
            &languages(["es"]),
        )
        .await
        .expect("translations");

    assert!(!result.contains_key("huge"));
    assert_eq!(result["ok"]["es"], "[es] Hi");
}

#[tokio::test]
async fn an_error_that_is_not_a_truncation_stops_the_batches() {
    struct Failing;

    #[async_trait]
    impl Translator for Failing {
        async fn translate(&self, _text: &str, _from: &str, _to: &[String]) -> Result<Translated, TranslateError> {
            Err(TranslateError::failed("The service is down."))
        }
    }

    let error = Failing
        .batch_translate(&texts([("a", "One")]), "en", &languages(["es"]))
        .await
        .expect_err("a failure");

    assert_eq!(error.to_string(), "The service is down.");
}

#[tokio::test]
async fn a_translator_with_only_translate_is_asked_for_each_text() {
    struct Shout;

    #[async_trait]
    impl Translator for Shout {
        async fn translate(&self, text: &str, _from: &str, to: &[String]) -> Result<Translated, TranslateError> {
            Ok(to
                .iter()
                .map(|language| (language.clone(), text.to_uppercase()))
                .collect())
        }
    }

    let result = Shout
        .batch_translate(&texts([("a", "one"), ("b", "two")]), "en", &languages(["es", "fr"]))
        .await
        .expect("translations");

    assert_eq!(result["a"]["fr"], "ONE");
    assert_eq!(result["b"]["es"], "TWO");
}
