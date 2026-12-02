use laratext::ScriptTexts;

fn extract(code: &str) -> laratext::Extracted {
    ScriptTexts::new(["text", "$text"]).extract(code)
}

fn texts(code: &str) -> Vec<(String, String)> {
    extract(code).texts.into_iter().collect()
}

fn pair(key: &str, text: &str) -> (String, String) {
    (key.to_owned(), text.to_owned())
}

#[test]
fn it_reads_a_call_between_jsx_text_full_of_apostrophes() {
    let code = r#"
<p>L'Andorra és petita, d'acord?</p>
<h1>{text('home.title', 'La guía más completa')}</h1>
<span>Què n'opines de l'estiu?</span>
{text('home.lead', "Tot el que cal saber")}
"#;

    let result = extract(code);

    assert_eq!(
        result.texts.into_iter().collect::<Vec<_>>(),
        [
            pair("home.title", "La guía más completa"),
            pair("home.lead", "Tot el que cal saber")
        ]
    );
    assert!(result.unreadable.is_empty());
}

#[test]
fn it_reads_escaped_quotes_and_javascript_escapes() {
    let code = r#"
text('a', 'l\'Andorra');
text('b', "Diu \"hola\"");
text('c', 'Line one\nLine two\tTabbed');
text('d', 'à \u{1F600} 😀 \x41');
text('e', 'Back\\slash');
text('f', `It's fine`);
"#;

    let found = extract(code).texts;

    assert_eq!(found["a"], "l'Andorra");
    assert_eq!(found["b"], "Diu \"hola\"");
    assert_eq!(found["c"], "Line one\nLine two\tTabbed");
    assert_eq!(found["d"], "à 😀 😀 A");
    assert_eq!(found["e"], "Back\\slash");
    assert_eq!(found["f"], "It's fine");
}

#[test]
fn it_reads_a_surrogate_pair() {
    assert_eq!(texts(r"text('a', '😀')"), [pair("a", "😀")]);
}

#[test]
fn it_reads_a_call_split_over_several_lines_with_a_third_argument() {
    let code = "const label = text(\n  'feed.comments',\n  'Un comentario|:count comentarios',\n  { count: post.comments_count },\n);";

    assert_eq!(texts(code), [pair("feed.comments", "Un comentario|:count comentarios")]);
}

#[test]
fn it_reads_vue_templates_and_svelte_markup() {
    let vue = r#"<template>
  <input :placeholder="$text('search.placeholder', 'Busca l\'article')" />
  <p>{{ $text("search.empty", "No hi ha resultats") }}</p>
</template>"#;

    let svelte = "<script>\n  const text = useText();\n</script>\n<button>{text('cart.add', 'Afegeix')}</button>";

    assert_eq!(
        texts(vue),
        [
            pair("search.placeholder", "Busca l'article"),
            pair("search.empty", "No hi ha resultats")
        ]
    );
    assert_eq!(texts(svelte), [pair("cart.add", "Afegeix")]);
}

#[test]
fn it_reads_this_dollar_text_from_an_alpine_component() {
    let code = "Alpine.data('cart', () => ({ label() { return this.$text('cart.total', 'Total'); } }));";

    assert_eq!(texts(code), [pair("cart.total", "Total")]);
}

#[test]
fn it_ignores_names_that_only_end_like_the_function() {
    let code = "setText('a', 'b');\npost.text('c', 'd');\nconst body = await response.text();\ncontext('e', 'f');\nconst text = useText();";

    let result = extract(code);

    assert!(result.texts.is_empty());
    assert!(result.unreadable.is_empty());
}

#[test]
fn it_reads_custom_function_names_without_catching_longer_ones() {
    let code = "t('landing.beta', 'Beta');\nset('x', 'y');\n'a,b'.split(',');\nimport('./page.js');";

    let result = ScriptTexts::new(["t"]).extract(code);

    assert_eq!(
        result.texts.into_iter().collect::<Vec<_>>(),
        [pair("landing.beta", "Beta")]
    );
    assert!(result.unreadable.is_empty());
}

#[test]
fn it_reports_calls_it_cannot_read_with_their_line() {
    let code = "text('ok', 'Fine');\ntext(`rooms.${type}`, 'Room');\ntext('greeting', `Hola ${name}`);\ntext(key, 'Text');\ntext('joined', 'Hola ' + name);";

    let result = extract(code);

    assert_eq!(result.texts.into_iter().collect::<Vec<_>>(), [pair("ok", "Fine")]);
    assert_eq!(
        result.unreadable.iter().map(|call| call.line).collect::<Vec<_>>(),
        [2, 3, 4, 5]
    );
    assert!(result.unreadable[2].call.starts_with("text(key"));
}

#[test]
fn a_definition_is_not_reported_as_a_call() {
    let code = "export function text(key, source = '', replace = {}) {\n  return key;\n}";

    assert!(extract(code).unreadable.is_empty());
}

#[test]
fn a_one_argument_call_gets_its_text_from_the_key() {
    assert_eq!(
        texts("{text('pages.contact_us')}"),
        [pair("pages.contact_us", "Contact Us")]
    );
}

#[test]
fn a_call_with_a_text_wins_over_one_with_a_key_alone() {
    assert_eq!(
        texts("text('save'); text('save', 'Save changes');"),
        [pair("save", "Save changes")]
    );
}

#[test]
fn it_reads_a_multi_line_call_with_windows_line_endings() {
    let code = "const label = text(\r\n  'cart.empty',\r\n  'El carro està buit'\r\n);\r\n";

    assert_eq!(texts(code), [pair("cart.empty", "El carro està buit")]);
}

#[test]
fn a_file_that_is_not_valid_utf8_is_reported_not_half_read() {
    let result = ScriptTexts::new(["text"]).extract_bytes(b"text('a', 'Caf\xE9');");

    assert!(result.texts.is_empty());
    assert_eq!(result.unreadable[0].call, "Not valid UTF-8");
}

#[test]
fn a_call_written_in_a_comment_is_reported_rather_than_skipped_in_silence() {
    let code = "/** Usage: text(key, source) inside a component. */\ntext('ok', 'Fine');";

    let result = extract(code);

    assert_eq!(result.texts.into_iter().collect::<Vec<_>>(), [pair("ok", "Fine")]);
    assert_eq!(result.unreadable.iter().map(|call| call.line).collect::<Vec<_>>(), [1]);
}

#[test]
fn a_double_quoted_key_with_a_dollar_is_literal_in_javascript() {
    assert_eq!(texts(r#"text("price.$", "Price")"#), [pair("price.$", "Price")]);
}
