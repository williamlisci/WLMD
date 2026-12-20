# Markdown Preview (Tauri 2 + Rust, Windows)

Ứng dụng desktop đọc và preview file .md chứa nhiều công thức toán (tối đa ~1500 dòng).
Tài liệu chi tiết nằm trong `docs/`, chỉ đọc khi cần:
- `docs/spec.md`: tính năng, phạm vi, tiêu chí hoàn thành theo giai đoạn.
- `docs/architecture.md`: module, Tauri command, hợp đồng render, watcher, bảo mật.

## Trạng thái repository hiện tại

Kho mã hiện ở giai đoạn scaffold: `Cargo.toml` và `src/main.rs` là một chương trình Rust tối giản, chưa có dependency, source Tauri, frontend TypeScript hay test. `docs/spec.md` và `docs/architecture.md` mô tả kiến trúc đích, không phải code đã triển khai.

Không sử dụng README hoặc tài liệu cấu hình khác ngoài hai tài liệu trong `docs/` làm nguồn yêu cầu. Cấu trúc `src-tauri/`, `src/editor/`, `src/preview/` và các lệnh Tauri trong tài liệu kiến trúc là mục tiêu; tạo chúng chỉ khi triển khai đúng giai đoạn.

## Tech stack
- Backend: Rust, Tauri 2, pulldown-cmark, ammonia, notify, notify-debouncer-mini.
- Frontend: TypeScript, CodeMirror 6, Highlight.js, KaTeX, Mermaid.
- Nền tảng: Windows, WebView2.

## Build, test và lint

Hiện tại chỉ có Rust CLI ở thư mục gốc:

- Chạy chương trình: `cargo run --manifest-path Cargo.toml`
- Build: `cargo build --manifest-path Cargo.toml`
- Chạy toàn bộ test: `cargo test --manifest-path Cargo.toml`
- Chạy một test theo tên hoặc bộ lọc: `cargo test --manifest-path Cargo.toml <test_name>`
- Chạy test trong một module cụ thể: `cargo test --manifest-path Cargo.toml <module_path>::`
- Format: `cargo fmt --manifest-path Cargo.toml --all`
- Kiểm tra format không sửa file: `cargo fmt --manifest-path Cargo.toml --all -- --check`
- Clippy: `cargo clippy --manifest-path Cargo.toml --all-targets --all-features -- -D warnings`

Các lệnh sau chỉ khả dụng sau khi khung Tauri/frontend được thêm theo tài liệu kiến trúc:

- Dev Tauri: `pnpm run tauri dev`
- Build Tauri: `pnpm run tauri build`
- Test frontend: `pnpm test`
- Test Rust trong Tauri: `cargo test --manifest-path src-tauri/Cargo.toml`

Khi test Rust trong module con, dùng bộ lọc phía sau `cargo test --manifest-path src-tauri/Cargo.toml -- <test_name>` nếu lệnh đã tách test binary.

## Kiến trúc đích

- Frontend TypeScript được chia theo `editor/`, `preview/`, `split/`, `scrollsync/` và `tabs/` trong `src/`.
- Backend Tauri được chia theo `markdown_engine/`, `file_manager/`, `file_watcher/`, `asset_resolver/` và `security/` trong `src-tauri/src/`.
- `tab_id` là danh tính tài liệu xuyên suốt frontend/Rust. Rust lưu đường dẫn đã canonicalize; frontend không truyền đường dẫn thô vào Tauri command.
- DocumentState giữ nội dung theo tab, hash đĩa, dirty state, line ending, BOM, doc version, request/render state, cache HTML, anchor và ResizeObserver.
- Live Preview gửi toàn bộ nội dung, debounce 200–300 ms, gắn `request_id` tăng dần và hủy kết quả cũ ở frontend. Rust có thể hoàn thành không theo thứ tự, vì vậy không được bỏ qua lọc `doc_version`/`request_id`.
- Khi lưu, dùng hash của byte thô để phát hiện xung đột; ghi atomic trong cùng thư mục rồi rename. Watcher theo thư mục cha và định tuyến sự kiện tới tab qua đường dẫn đã canonicalize.
- HTML Markdown phải qua `ammonia`; công thức toán được trích/escape riêng và render bằng KaTeX ở frontend. Mermaid chỉ chạy strict và xuất SVG ở frontend.
- `mdasset://` là giao thức duy nhất cho tài nguyên cục bộ. Không dùng Tauri Asset Protocol với scope động.

## Quy tắc bắt buộc
- Không nối đường dẫn bằng chuỗi. Dùng `PathBuf` và `OsStr`.
- Mọi Tauri command nhận `tab_id`, không nhận đường dẫn thô từ frontend.
- HTML từ Markdown phải qua `ammonia` trước khi render. Không bỏ qua bước này.
- Ảnh cục bộ chỉ được phục vụ qua `mdasset://`, theo đúng quy trình kiểm tra đường dẫn trong `docs/architecture.md`. Không dùng Asset Protocol với scope động.
- Đọc file: chuẩn hóa về LF, ghi nhớ BOM và line ending gốc. Ghi file: khôi phục đúng line ending và BOM.
- Công thức toán không bao giờ được coi là HTML thô.
- Mermaid luôn chạy với `securityLevel: 'strict'`.
- Không thêm dependency mới khi chưa hỏi lại.
- Mỗi tính năng mới phải có test tương ứng (golden test cho công thức, test bảo mật cho đường dẫn).

## Chuẩn code
- Rust: `cargo fmt` và `cargo clippy` không có cảnh báo. Trả lỗi bằng `Result`, không dùng `unwrap()` trong code production.
- TypeScript: bật strict mode, không dùng `any`.
- Code và tên định danh bằng tiếng Anh. Tài liệu viết bằng tiếng Việt.