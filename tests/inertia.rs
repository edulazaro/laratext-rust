mod common;

use laratext::Text;
use laravel::inertia::{self, Props, props};
use laravel::prelude::Request;
use laravel::testing::prelude::*;
use serde_json::json;

use common::{configure, lang, put};

struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, _request: &Request) -> laravel::Result<Props> {
        Ok(props! {
            texts => Text::frontend(["header", "footer"], None),
        })
    }
}

async fn cart() -> inertia::Page {
    inertia::render(
        "Cart",
        props! {
            pageTexts => Text::frontend("cart", None),
        },
    )
}

fn inertia_app() -> Application {
    configure()
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/cart", cart);
            });
        })
        .create()
}

fn prepare() {
    put(
        "resources/views/app.html",
        "<!DOCTYPE html><html><body>{{ inertia }}</body></html>",
    );
    put(
        "resources/js/pages/Cart.tsx",
        "export default function Cart() { return null; }",
    );

    lang(
        "en",
        json!({ "header.search": "Search", "header": "Header", "footer.copy": "(c)", "cart.total": "Total: :amount", "other.key": "Other" }),
    );
    lang(
        "es",
        json!({ "header.search": "Buscar", "footer.copy": "©", "cart.total": "Total: :amount", "cart.items": "Un artículo|:count artículos", "other.key": "Otro" }),
    );
}

#[laravel::test(app = inertia_app)]
async fn the_common_texts_are_shared_with_every_page_in_the_current_locale(app: Application) {
    prepare();

    app.get("/cart")
        .await
        .assert_inertia()
        .component("Cart")
        .equals("texts.locale", "en")
        .equals(
            "texts.lines",
            json!({ "header.search": "Search", "header": "Header", "footer.copy": "(c)" }),
        )
        .missing("texts.lines.other");

    app.get("/cart")
        .header("accept-language", "es-ES,es;q=0.9")
        .await
        .assert_inertia()
        .equals("texts.locale", "es")
        .equals("texts.lines", json!({ "header.search": "Buscar", "footer.copy": "©" }));
}

#[laravel::test(app = inertia_app)]
async fn a_page_adds_its_own_texts(app: Application) {
    prepare();

    app.get("/cart")
        .header("accept-language", "es")
        .await
        .assert_inertia()
        .equals("pageTexts.locale", "es")
        .equals(
            "pageTexts.lines",
            json!({ "cart.total": "Total: :amount", "cart.items": "Un artículo|:count artículos" }),
        );
}

#[laravel::test(app = inertia_app)]
async fn a_key_not_translated_yet_is_left_out_so_the_browser_shows_its_source_text(app: Application) {
    prepare();

    app.get("/cart")
        .header("accept-language", "fr")
        .await
        .assert_inertia()
        .equals("texts.locale", "fr")
        .equals("texts.lines", json!({}));
}

#[laravel::test(app = inertia_app)]
async fn the_payload_is_the_one_the_javascript_module_reads(app: Application) {
    prepare();

    let frontend = app
        .scope(async || serde_json::to_value(Text::frontend("cart", Some("en"))).expect("a payload"))
        .await;

    assert_eq!(
        frontend,
        json!({ "locale": "en", "lines": { "cart.total": "Total: :amount" } })
    );
}
