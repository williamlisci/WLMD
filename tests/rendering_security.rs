use wlmd::markdown_engine::render_markdown;

#[test]
fn ammonia_preserves_source_mapping_and_allowed_classes() {
    let rendered = render_markdown(
        "<div class=\"math math-display\" data-source-line=\"2\" data-source-end=\"4\" style=\"color:red\">x</div>\n",
    )
    .expect("markdown should render");

    assert!(rendered.html.contains("class=\"math math-display\""));
    assert!(rendered.html.contains("data-source-line=\"2\""));
    assert!(rendered.html.contains("data-source-end=\"4\""));
    assert!(!rendered.html.contains("style="));
}

#[test]
fn ammonia_allows_only_image_data_urls() {
    let rendered = render_markdown(
        "<img src=\"data:image/png;base64,AAAA\" alt=\"allowed\"><img src=\"data:text/html,AAAA\" alt=\"blocked\">\n",
    )
    .expect("markdown should render");

    assert!(
        rendered.html.contains("src=\"data:image/png;base64,AAAA\""),
        "sanitized HTML: {}",
        rendered.html
    );
    assert!(!rendered.html.contains("data:text/html"));
}

#[test]
fn ammonia_allows_mdasset_only_for_image_sources() {
    let rendered = render_markdown(
        "<img src=\"mdasset://tab-1/images/a.png\" alt=\"local\"><a href=\"mdasset://tab-1/secret\">blocked</a>\n",
    )
    .expect("markdown should render");

    assert!(
        rendered
            .html
            .contains("src=\"mdasset://tab-1/images/a.png\"")
    );
    assert!(
        !rendered.html.contains("href=\"mdasset:"),
        "sanitized HTML: {}",
        rendered.html
    );
}
