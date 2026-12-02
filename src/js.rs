//! The JavaScript module, which `laratext:publish` copies into an application and which the
//! provider serves under `/vendor/laratext/`.

/// The files of the module: the path inside the module, and its content.
pub const FILES: &[(&str, &str)] = &[
    ("alpine.d.ts", include_str!("../resources/js/alpine.d.ts")),
    ("alpine.js", include_str!("../resources/js/alpine.js")),
    ("index.d.ts", include_str!("../resources/js/index.d.ts")),
    ("index.js", include_str!("../resources/js/index.js")),
    ("inertia/react.d.ts", include_str!("../resources/js/inertia/react.d.ts")),
    ("inertia/react.js", include_str!("../resources/js/inertia/react.js")),
    (
        "inertia/svelte.d.ts",
        include_str!("../resources/js/inertia/svelte.d.ts"),
    ),
    ("inertia/svelte.js", include_str!("../resources/js/inertia/svelte.js")),
    ("inertia/vue.d.ts", include_str!("../resources/js/inertia/vue.d.ts")),
    ("inertia/vue.js", include_str!("../resources/js/inertia/vue.js")),
    ("package.json", include_str!("../resources/js/package.json")),
    ("plural.d.ts", include_str!("../resources/js/plural.d.ts")),
    ("plural.js", include_str!("../resources/js/plural.js")),
    ("vue.d.ts", include_str!("../resources/js/vue.d.ts")),
    ("vue.js", include_str!("../resources/js/vue.js")),
];
