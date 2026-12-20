use wlmd::markdown_engine::{LineEnding, LineMap, normalize_file_content, render_markdown};

#[test]
fn renders_gfm_and_inline_math_to_golden_html() {
    let rendered = render_markdown("# Core\n\nA ~~strike~~ and $x_1 * y | z < t > q$.\n").unwrap();

    assert_eq!(
        rendered.html,
        concat!(
            "<h1 data-source-line=\"1\" data-source-end=\"1\">Core</h1>\n",
            "<p data-source-line=\"3\" data-source-end=\"3\">",
            "A <del>strike</del> and ",
            "<span class=\"math math-inline\">x_1 * y | z &lt; t &gt; q</span>.",
            "</p>\n"
        )
    );
}

#[test]
fn renders_gfm_tables_task_lists_and_footnotes() {
    let rendered = render_markdown(
        "| name | value |\n| --- | --- |\n| x | 1 |\n\n- [x] done\n- [ ] todo\n\nnote[^1]\n\n[^1]: detail\n",
    )
    .unwrap();

    assert!(rendered.html.contains("<table data-source-line=\"1\""));
    assert!(
        rendered.html.contains("<th"),
        "unexpected GFM output: {}",
        rendered.html
    );
    assert!(rendered.html.contains("<input"));
    assert!(rendered.html.contains("type=\"checkbox\""));
    assert!(rendered.html.contains("checked=\"\""));
    assert!(rendered.html.contains("disabled=\"\""));
    assert!(rendered.html.contains("detail"));
}

#[test]
fn escaped_dollars_are_not_extracted_as_math() {
    let rendered = render_markdown(r"Cost is \$5; literal \$x$ stays text.").unwrap();

    assert_eq!(
        rendered.html,
        "<p data-source-line=\"1\" data-source-end=\"1\">Cost is $5; literal $x$ stays text.</p>\n"
    );
}

#[test]
fn renders_mermaid_without_a_code_wrapper() {
    let rendered = render_markdown("```mermaid\nA --> B\n```\n").unwrap();

    assert_eq!(
        rendered.html,
        "<pre class=\"mermaid\" data-source-line=\"1\" data-source-end=\"3\">A --&gt; B\n</pre>\n"
    );
}

#[test]
fn sanitizes_raw_html_and_preserves_source_mapping() {
    let rendered =
        render_markdown(
            "<script>alert(1)</script><p onclick=\"alert(2)\">safe</p><a href=\"javascript:alert(3)\">link</a><a href=\"https://example.test/$x$\">math URL</a>\n",
        )
        .unwrap();

    assert!(!rendered.html.contains("<script"));
    assert!(!rendered.html.contains("onclick"));
    assert!(!rendered.html.contains("javascript:"));
    assert!(!rendered.html.contains("WLMDMATH"));
    assert!(!rendered.html.contains("math-inline"));
    assert!(rendered.html.contains("safe"));
}

#[test]
fn renders_display_math_and_preserves_math_in_code() {
    let rendered = render_markdown("$$\na & b\n$$\n\n```text\n$x$\n```\n").unwrap();

    assert_eq!(
        rendered.html,
        concat!(
            "<div class=\"math math-display\" data-source-line=\"1\" ",
            "data-source-end=\"3\">\na &amp; b\n</div>\n",
            "<pre data-source-line=\"5\" data-source-end=\"7\">",
            "<code class=\"language-text\">$x$\n</code></pre>\n"
        )
    );
}

#[test]
fn maps_block_lines_independently_of_line_endings() {
    let lf = render_markdown("first\n\nsecond\n").unwrap();
    let crlf = render_markdown("first\r\n\r\nsecond\r\n").unwrap();
    let bom = render_markdown("\u{feff}first\n\nsecond\n").unwrap();

    assert_eq!(lf.html, crlf.html);
    assert_eq!(lf.html, bom.html);
    assert!(
        lf.html
            .contains("data-source-line=\"1\" data-source-end=\"1\"")
    );
    assert!(
        lf.html
            .contains("data-source-line=\"3\" data-source-end=\"3\"")
    );
}

#[test]
fn normalizes_bom_and_crlf_while_retaining_original_format() {
    let normalized = normalize_file_content(b"\xef\xbb\xbfalpha\r\nbeta\r\n").unwrap();

    assert_eq!(normalized.content, "alpha\nbeta\n");
    assert!(normalized.has_bom);
    assert_eq!(normalized.line_ending, LineEnding::Crlf);
}

#[test]
fn line_map_uses_utf8_byte_offsets() {
    let content = "one\n二\nthree";
    let lines = LineMap::new(content);

    assert_eq!(lines.line_for_offset(0), Some(1));
    assert_eq!(lines.line_for_offset("one\n".len()), Some(2));
    assert_eq!(lines.line_for_offset("one\n二\n".len()), Some(3));
    assert_eq!(lines.line_for_offset(content.len() + 1), None);
}
