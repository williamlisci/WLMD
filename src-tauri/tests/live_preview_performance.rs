use std::time::{Duration, Instant};

use wlmd::markdown_engine::render_markdown;

#[test]
fn renders_a_1500_line_document_with_inline_math() {
    let source = (1..=1500)
        .map(|line| format!("Equation {line}: $x_{line}^2 + y^2 = z^2$"))
        .collect::<Vec<_>>()
        .join("\n");

    let started_at = Instant::now();
    let rendered = render_markdown(&source).expect("document should render");
    let elapsed = started_at.elapsed();

    assert_eq!(
        rendered.html.matches("class=\"math math-inline\"").count(),
        1500
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "Markdown rendering took {} ms",
        elapsed.as_millis()
    );
    println!("1500-line Rust Markdown render: {} ms", elapsed.as_millis());
}
