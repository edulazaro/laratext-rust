mod common;

use laravel::testing::prelude::*;
use serde_json::json;

use common::{create, lang, put};

const PAGE: &str = r#"<html lang="{{ locale() }}">
<h1>{{ text('page.title', 'Welcome') }}</h1>
<p>{{ text('page.greeting', 'Hello, :name!', {'name': user}) }}</p>
<p>{{ text("page.items", "One item|:count items", {"count": items}) }}</p>
<p>{{ text('page.key_alone') }}</p>
<p>{{ text(key='page.named', default='Named :n', replace={'n': 1.5}) }}</p>
<p>{{ text('page.html', '<b>bold</b>') }}</p>
<p>{{ text('page.forced', 'Forced', none, 'fr') }}</p>
{{ texts(['page', 'header']) }}
</html>
"#;

fn prepare() {
    put("resources/views/page.html", PAGE);

    lang(
        "en",
        json!({
            "page.title": "Welcome",
            "page.greeting": "Hello, :name!",
            "page.items": "One item|:count items",
            "header.search": "Search",
        }),
    );
    lang(
        "es",
        json!({
            "page.title": "Bienvenido",
            "page.greeting": "¡Hola, :name!",
            "page.items": "Un artículo|:count artículos",
            "page.key_alone": "Solo la clave",
            "header.search": "Buscar </script>",
        }),
    );
    lang("fr", json!({ "page.forced": "Forcé" }));
}

#[laravel::test(app = create)]
async fn a_page_renders_in_the_locale_the_middleware_detects(app: Application) {
    prepare();

    app.get("/page")
        .await
        .assert_ok()
        .assert_see("<html lang=\"en\">")
        .assert_see("<h1>Welcome</h1>")
        .assert_see("<p>Hello, Ana!</p>")
        .assert_see("<p>5 items</p>")
        .assert_see("<p>Key Alone</p>")
        .assert_see("<p>Named 1.5</p>");

    app.get("/page")
        .header("accept-language", "es-ES,es;q=0.9,en;q=0.8")
        .await
        .assert_ok()
        .assert_see("<html lang=\"es\">")
        .assert_see("<h1>Bienvenido</h1>")
        .assert_see("<p>¡Hola, Ana!</p>")
        .assert_see("<p>5 artículos</p>")
        .assert_see("<p>Solo la clave</p>");
}

#[laravel::test(app = create)]
async fn the_query_string_picks_the_locale_too(app: Application) {
    prepare();

    app.get("/page?locale=es").await.assert_see("<h1>Bienvenido</h1>");
}

#[laravel::test(app = create)]
async fn the_function_escapes_what_it_prints(app: Application) {
    prepare();

    app.get("/page")
        .await
        .assert_see("<p>&lt;b&gt;bold&lt;/b&gt;</p>")
        .assert_dont_see("<p><b>bold</b></p>");
}

#[laravel::test(app = create)]
async fn a_locale_argument_wins_over_the_request(app: Application) {
    prepare();

    app.get("/page").await.assert_see("<p>Forcé</p>");
}

#[laravel::test(app = create)]
async fn the_texts_function_prints_the_script_tag_of_the_locale(app: Application) {
    prepare();

    let response = app.get("/page").header("accept-language", "es").await;

    response.assert_see(
        "<script type=\"application/json\" data-laratext>{\"locale\":\"es\",\"lines\":{\"page.title\":\"Bienvenido\",",
    );
    response.assert_see("\"header.search\":\"Buscar \\u003C/script\\u003E\"");
}

#[laravel::test(app = create)]
async fn the_javascript_module_is_served_from_the_vendor_assets(app: Application) {
    app.get("/vendor/laratext/index.js")
        .await
        .assert_ok()
        .assert_see("export function createText");

    app.get("/vendor/laratext/plural.js").await.assert_ok();
    app.get("/vendor/laratext/inertia/react.js").await.assert_ok();
}
