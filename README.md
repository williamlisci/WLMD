# WLMD — Markdown Preview

WLMD là ứng dụng desktop trên Windows để soạn thảo và xem trước tài liệu Markdown. Ứng dụng có chế độ Editor, Preview hoặc chia đôi; hỗ trợ công thức LaTeX và sơ đồ Mermaid, phù hợp với tài liệu kỹ thuật và ghi chú có nhiều công thức.

> **Trạng thái:** dự án đang được phát triển. README này mô tả các chức năng hiện đã có trong mã nguồn; những tính năng chưa được triển khai không được xem là đã hỗ trợ.

## Chức năng

- Mở file `.md` và `.markdown` bằng hộp thoại hoặc kéo thả vào ứng dụng.
- Soạn thảo với CodeMirror 6, xem trước trực tiếp và chuyển đổi giữa Editor, Preview, chế độ chia đôi.
- Đồng bộ cuộn giữa vùng soạn thảo và bản xem trước.
- Hỗ trợ CommonMark cùng bảng, task list, footnote và strikethrough.
- Hiển thị công thức inline `$...$` và display `$$...$$` bằng KaTeX.
- Render code block Mermaid bằng chế độ bảo mật nghiêm ngặt.
- Hiển thị ảnh cục bộ từ đường dẫn tương đối qua giao thức `mdasset://`, giới hạn trong thư mục tài liệu.
- Mở nhiều tài liệu ở các tab; không mở trùng cùng một file.
- Tìm kiếm và thay thế, bao gồm phân biệt hoa thường, khớp toàn từ và biểu thức chính quy.
- Lưu file có phát hiện xung đột nếu nội dung trên đĩa đã đổi; xử lý thay đổi bên ngoài với lựa chọn tải lại, giữ bản đang sửa hoặc xem nội dung hai phiên bản.
- Giữ BOM UTF-8 và kiểu xuống dòng ban đầu (LF, CRLF hoặc CR) khi lưu.
- Làm sạch HTML Markdown trước khi đưa vào bản xem trước.

## Công nghệ

| Phần | Công nghệ |
| --- | --- |
| Ứng dụng desktop | Tauri 2, Rust |
| Markdown và bảo vệ HTML | `pulldown-cmark`, `ammonia` |
| Theo dõi file | `notify`, `notify-debouncer-mini` |
| Giao diện | TypeScript, CodeMirror 6, Vite |
| Công thức và sơ đồ | KaTeX, Mermaid |
| Quản lý gói frontend | pnpm |
| Nền tảng hiện tại | Windows, WebView2 |

## Cài đặt ứng dụng

### Cài từ bộ cài

Chạy file `WLMD_<phiên-bản>_x64-setup.exe` và làm theo hướng dẫn của NSIS. Cấu hình hiện tại cài cho người dùng hiện tại; nếu máy chưa có WebView2 Runtime, bộ cài được cấu hình tải bootstrapper WebView2 để cài đặt. Vì vậy, máy cần có kết nối Internet nếu phải tải runtime.

### Chạy file `.exe` trực tiếp

Có thể chạy `src-tauri\target\release\temp-app.exe` sau khi build. Đây là executable của ứng dụng, không phải bộ cài độc lập: máy chạy vẫn cần WebView2 Runtime. Khi cài hoặc phân phối cho người dùng, nên dùng bộ cài NSIS.

## Build trên Windows

### Yêu cầu

- Windows 10/11 64-bit.
- Node.js và pnpm.
- Rust stable với target MSVC.
- Visual Studio Build Tools hoặc Visual Studio, bao gồm workload **Desktop development with C++** và Windows SDK.
- WebView2 Runtime để chạy ứng dụng. Bộ cài được cấu hình tải WebView2 bootstrapper khi cần.

### Cài dependencies và chạy ứng dụng

Mở PowerShell tại thư mục gốc repository:

```powershell
pnpm install --frozen-lockfile
pnpm tauri dev
```

### Kiểm tra và build

```powershell
# Build frontend và kiểm tra TypeScript
pnpm build

# Test frontend
pnpm test

# Test Markdown engine ở crate gốc
cargo test --manifest-path Cargo.toml

# Test ứng dụng Tauri
cargo test --manifest-path src-tauri/Cargo.toml

# Tạo executable release và bộ cài NSIS
pnpm tauri build
```

Tauri chạy frontend build trước khi đóng gói. Sau khi build thành công, các artifact Windows được tạo tại:

```text
src-tauri\target\release\temp-app.exe
src-tauri\target\release\bundle\nsis\WLMD_<phiên-bản>_x64-setup.exe
```

Đường dẫn bộ cài dùng phiên bản trong `src-tauri\tauri.conf.json`. Tên executable hiện là `temp-app.exe` theo `name` trong `src-tauri\Cargo.toml`; tên sản phẩm hiển thị và tên installer là WLMD.

Tính SHA-256 của bộ cài để kiểm tra hoặc phát hành:

```powershell
Get-FileHash "src-tauri\target\release\bundle\nsis\WLMD_*_x64-setup.exe" -Algorithm SHA256
```

## Đồng bộ số phiên bản

Khi phát hành phiên bản mới, dùng cùng một chuỗi Semantic Versioning (ví dụ `0.2.0`) tại các manifest sau:

| File | Trường cần cập nhật |
| --- | --- |
| `package.json` | `version` |
| `src-tauri\tauri.conf.json` | `version` |
| `src-tauri\Cargo.toml` | `package.version` |
| `Cargo.toml` ở thư mục gốc | `package.version` |

`tauri.conf.json` quyết định phiên bản hiển thị trong tên bộ cài; hai `Cargo.toml` khai báo phiên bản của ứng dụng Rust và Markdown engine. Hãy cập nhật cả bốn giá trị trước khi build. Không cần sửa thủ công các file lock: Cargo sẽ cập nhật `Cargo.lock` tương ứng khi kiểm tra/build.

Có thể kiểm tra nhanh các giá trị bằng PowerShell sau khi cập nhật:

```powershell
$versions = @(
  (Get-Content package.json -Raw | ConvertFrom-Json).version
  (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
  (Select-String -Path src-tauri\Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value
  (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value
)

if (($versions | Select-Object -Unique).Count -ne 1) {
  throw "Version mismatch: $($versions -join ', ')"
}
"All versions match: $($versions[0])"
```
