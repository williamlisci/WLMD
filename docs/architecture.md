# Kiến trúc

## 1. Cấu trúc thư mục

```
src/            Frontend (TypeScript)
  editor/       CodeMirror 6
  preview/      render HTML, KaTeX, Mermaid
  split/        bố cục hai khung
  scrollsync/   bảng anchor và nội suy
  tabs/         TabManager, DocumentState
src-tauri/src/
  markdown_engine/   Markdown → HTML, sanitize
  file_manager/      đọc, ghi, BOM, line ending
  file_watcher/      WatchRegistry, định tuyến sự kiện
  asset_resolver/    handler mdasset://
  security/          kiểm tra đường dẫn
```

## 2. Tauri command

- `open_file(path) -> { tab_id, content, html, hash, line_ending, has_bom, doc_version }`
- `render_markdown(tab_id, request_id, doc_version, content) -> { request_id, doc_version, html }`
- `save_file(tab_id, content, expected_hash) -> { new_hash, line_ending, has_bom }`, hoặc lỗi `Conflict { disk_hash, disk_line_ending, disk_has_bom }`
- `reload_file(tab_id) -> { content, html, hash, line_ending, has_bom, doc_version }`
- `close_tab(tab_id)`. Idempotent: gọi hai lần không lỗi.

Mọi command dùng `tab_id`. Đường dẫn được lưu trong Rust và đã canonicalize khi mở tab.

## 3. DocumentState (frontend, theo tab)

`hash` trên đĩa, `dirty`, `line_ending`, `has_bom`, `doc_version`, `last_applied_request_id`, `AbortController` của render đang chờ, cache HTML, bảng anchor, `ResizeObserver`.

## 4. Live Preview và race condition

- Mỗi lần đổi nội dung: tăng `doc_version`, debounce 200–300 ms, rồi gửi `render_markdown` với `request_id` mới.
- Hủy yêu cầu trước bằng `AbortController`. Phía Rust vẫn chạy nốt, nên kết quả cũ bị loại ở frontend.
- Frontend chỉ áp dụng phản hồi khi `request_id > last_applied_request_id` và `doc_version` khớp.
- Rust chạy render trong `spawn_blocking` và không giữ trạng thái. Thứ tự hoàn thành có thể đảo, nên lọc theo `request_id` là bắt buộc.
- Gửi toàn bộ nội dung mỗi lần, không gửi diff. Với 1500 dòng là chấp nhận được.

## 5. Hợp đồng render

### 5.1 Toán

- Pulldown-cmark với `Options::ENABLE_MATH`. Xác minh phiên bản trong `Cargo.lock` có hỗ trợ tùy chọn này và xuất sự kiện math đúng kỳ vọng.
- Nếu không hỗ trợ: tiền xử lý tách `$...$` và `$$...$$` (không nằm trong code) thành placeholder, rồi thay bằng span sau khi render. Phương án này cần golden test riêng.
- Rust escape HTML của công thức và xuất `<span class="math math-inline">` hoặc `<div class="math math-display">`.
- Frontend lấy `textContent` và gọi `katex.render` với `throwOnError: false`, `trust: false`, `strict: 'warn'`.
- Công thức trong code block không được xử lý như toán.

### 5.2 Mermaid

- Code block `mermaid` xuất ra `<pre class="mermaid">` đã escape, không đi qua syntax highlighting.
- Frontend chạy Mermaid với `securityLevel: 'strict'`.
- SVG của Mermaid không qua ammonia, vì được tạo ở frontend từ nguồn đã sanitize.

### 5.3 Whitelist ammonia

Nguyên tắc: không liệt kê thì bị loại.

- **Thẻ:** `p, br, hr, h1–h6, ul, ol, li, input (checkbox, disabled), blockquote, pre, code, span, div, em, strong, del, s, sup, sub, a, img, table, thead, tbody, tr, th, td, section, ins, mark`.
- **MathML (tùy chọn):** chỉ tập con `math, semantics, mrow, mi, mn, mo, msup, msub, msubsup, mfrac, msqrt, mroot, mtext, mspace, mtable, mtr, mtd, munder, mover, munderover, mstyle`, không có `href`, `style`, `xlink:*`.
- **`class`:** giữ nguyên giá trị trên `span, div, pre, code, sup, section, li, input`.
- **`id`:** trên `h1–h6, li, sup, section`.
- **`href`:** `http`, `https`, `mailto`, hoặc đường dẫn tương đối.
- **`src`:** `mdasset:`, `http`, `https`, hoặc `data:image/png|jpeg|gif|webp`.
- **`data-source-line`, `data-source-end`:** trên `p, h1–h6, li, table, blockquote, pre, div`. Phải khai báo tường minh trong builder của ammonia, nếu không sẽ bị xóa âm thầm.
- **Khác:** `alt, title` (img, a), `align` (td, th), `type, checked, disabled` (input).
- **Bị chặn:** mọi `on*`, `style`, `script`, `iframe`, `object`, `embed`, `form`, `javascript:`, và `data:` không phải ảnh.

## 6. Ánh xạ dòng và line ending

1. Đọc file, chuẩn hóa `\r\n` và `\r` về `\n`. Lưu `line_ending` gốc và `has_bom`.
2. Số dòng của offset = số `\n` trước offset + 1.
3. Tính trước mảng `line_starts`, đổi offset sang dòng bằng tìm kiếm nhị phân.
4. `data-source-line` là dòng bắt đầu block, `data-source-end` là dòng kết thúc. Chỉ gắn cho block cấp khối.

Khi ghi, chuyển LF về `line_ending` đã lưu và thêm BOM nếu `has_bom`.

## 7. ScrollSync

- Sau khi render, KaTeX và Mermaid xong, và ảnh tải xong: dựng bảng anchor từ `offsetTop` của các block có `data-source-line`.
- Dùng `ResizeObserver` để dựng lại khi chiều cao thay đổi.
- Editor → Preview: tìm hai anchor bao quanh dòng hiện tại, nội suy tuyến tính trong khoảng `[source-line, source-end]` của block.
- Preview → Editor: làm ngược lại.
- Editor lấy vị trí pixel bằng `coordsAtPos` hoặc `lineBlockAt` của CodeMirror.

## 8. Lưu file (`save_file`)

1. Mutex theo đường dẫn đã canonicalize.
2. So sánh hash trên đĩa với `expected_hash`. Không khớp thì trả `Conflict` và không ghi.
3. Khớp thì đặt cờ "đang ghi" theo đường dẫn, ghi file tạm cùng thư mục, rồi rename sang file đích. Thử lại có giới hạn nếu bị khóa.
4. Sự kiện do chính app tạo ra được nhận diện bằng cờ, hoặc bằng hash: nếu hash đĩa bằng `new_hash` vừa ghi thì bỏ qua. Điều này xử lý trường hợp Rename đến muộn sau khi cờ hết hạn.

Hash tính trên byte thô (gồm BOM và CRLF). Nên mọi thay đổi line ending hay BOM bên ngoài đều đi qua đường xung đột.

## 9. Watcher và WatchRegistry

- `WatchRegistry`: thư mục cha đã canonicalize → (handle watcher, tập `tab_id`).
- Mở tab: thêm `tab_id` vào tập, tạo watcher nếu chưa có. Đóng tab: xóa khỏi tập, hủy watcher khi tập rỗng.
- Định tuyến sự kiện theo đường dẫn đã canonicalize đến đúng tab. Không có tab nào mở file thì bỏ qua.
- Một file chỉ mở ở một tab. Mở lại file đã mở thì chuyển sang tab đó.
- Theo dõi thư mục cha, xử lý Create, Modify, Rename và Remove. Với Rename hoặc Remove, chờ ngắn rồi kiểm tra file còn tồn tại không.
- Debounce và loại bỏ sự kiện trùng lặp.

Quy trình khi file đổi bên ngoài:
- Không `dirty`: tự reload.
- `dirty` và hash khác: hiện hộp thoại với ba lựa chọn: tải lại từ đĩa, giữ bản của mình, hoặc xem khác biệt.

## 10. Đường dẫn `mdasset://`

Thứ tự kiểm tra bắt buộc:

1. Lấy path từ URI, decode percent-encoding đúng một lần.
2. Từ chối nếu có byte NUL, ký tự điều khiển, `\\` (UNC), `\\?\`, `\\.\`, hoặc ký tự ổ đĩa như `C:`.
3. Đổi `\` thành `/`, tách thành thành phần. Từ chối nếu có thành phần `..` ở bất kỳ đâu, kể cả sau decode. Bỏ qua `.` và chuỗi rỗng.
4. Ghép thư mục gốc của tab bằng `PathBuf::push`.
5. `canonicalize()`. Không tồn tại thì trả 404.
6. Kết quả phải `starts_with` thư mục gốc đã canonicalize. Không thì trả 403.
7. Phải là file thường, không phải thư mục, và không vượt giới hạn kích thước (ví dụ 20 MB).

Ghi chú:
- `canonicalize()` giải quyết symlink và junction, nên bước 6 chặn chúng thoát ra ngoài.
- Vòng lặp symlink khiến `canonicalize()` lỗi, handler trả 403 hoặc 404, không treo.
- Thư mục gốc của tab phải là đường dẫn cục bộ. Với UNC, app từ chối hoặc cảnh báo.
- Tên có khoảng trắng và tiếng Việt được giữ nguyên qua `OsString`.
- So sánh quyền dựa trên đường dẫn đã canonicalize, không so sánh chuỗi thuần vì Windows không phân biệt hoa thường.
- Khi viết lại `src` của ảnh, mã hóa từng thành phần, không mã hóa dấu `/`.

## 11. Đóng tab (`close_tab`)

- Frontend: hủy `AbortController`, xóa cache HTML và bảng anchor, hủy `ResizeObserver`, gỡ listener scroll.
- Rust: xóa `tab_id` khỏi `WatchRegistry`, hủy watcher nếu tập rỗng, xóa trạng thái liên quan, kể cả cờ "đang ghi".
- Không cache ảnh ở phía Rust.

## 12. CSP

```
default-src 'self';
img-src 'self' mdasset: data:;
style-src 'self' 'unsafe-inline';
script-src 'self';
```

Không dùng `unsafe-eval` hay `unsafe-inline` cho script.

## 13. Kiểm thử

- Golden test HTML cho từng tính năng, đặc biệt công thức toán.
- Toán: `$`, `$$`, `\$`, `_`, `*`, `|`, `<`, `>` trong công thức; công thức trong code block.
- Ammonia: `data-source-line` còn nguyên, `class` KaTeX không bị xóa.
- Ánh xạ dòng: LF và CRLF cho cùng `data-source-line`. Có BOM.
- ScrollSync: sai số với ma trận lớn và Mermaid cao.
- Race condition: nhiều `render_markdown` liên tiếp với độ trễ ngẫu nhiên, Preview luôn ở trạng thái yêu cầu mới nhất.
- Save và xung đột: đổi hash, đổi CRLF, đổi BOM bên ngoài.
- Atomic save: Rename đến muộn không gây reload giả. Hai tab không mở cùng file.
- `mdasset://`: `%2e%2e`, `..%2F`, `..\`, UNC, ổ đĩa khác, symlink và junction ra ngoài, vòng lặp symlink, thư mục, file quá lớn.
- Watcher với kiểu lưu của VS Code, Notepad và Notepad++.
- Đóng tab: `close_tab` gọi hai lần không lỗi. Không còn listener, anchor, watcher sót lại sau khi mở và đóng nhiều tab.
- Hiệu năng: file 1500 dòng nhiều công thức, đo thời gian Live Preview.