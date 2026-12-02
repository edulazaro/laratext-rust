use laratext::{Text, replace, text};

fn fixture(name: &str, kind: &str) {
    Text::get("key.simple.rs", Some("Simple Rust value"), &Replace::new(), None);
    Text::get("key.single.inside.rs", Some("Rust with 'single' quotes inside"), &Replace::new(), None);
    Text::get("key.double.inside.rs", Some("Rust with \"double\" quotes inside"), &Replace::new(), None);
    Text::get("key.alone.get", None, &Replace::new(), None);

    text("key.helper", "Helper function call");
    text("key.nospace","No space in call");
    text!("key.macro", "Macro call");
    text!("key.alone_macro");

    text!("key.welcome_user", "Welcome, :name!", replace! { name => name });

    text!(
        "key.items_in_cart",
        "You have :count items in your cart, :name.",
        replace! {
            count => 3,
            name => "Edu",
        },
    );

    text!("key.order_status", "Your order #:order_id is :status.", replace! { order_id => "12345", status => kind });
    text!("key.placeholder_escaped", "This is a placeholder: ':name' that should not replace.", replace! { name => "Edu" });
    text!("key.multiline", "First line\nsecond line");
    text("key.raw", r#"Raw "quoted" text"#);
    text("key.continued", "A long text \
                           on two lines");
    text("key.unicode", "Caf\u{e9} \x41");

    // None of these can be read, and none may swallow the calls around them.
    text(&format!("rooms.{kind}"), "Dynamic key");
    text(kind, "Variable key");
    text("key.concatenated", &format!("Hello {name}"));
    text("rooms.".to_owned() + kind, "Concatenated key");
    response.text();
    context.text("key.method", "A method of another object");
    setText("key.longer_name", "Not a call");

    text("key.after_the_dynamic_ones", "Still read");
}

pub fn text(key: &str, default: &str) -> String {
    Text::get(key, Some(default), &Replace::new(), None)
}
