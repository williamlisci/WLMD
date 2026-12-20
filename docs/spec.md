# Đặc tả: Markdown Preview

## 1. Mục tiêu

Ứng dụng desktop trên Windows để đọc và xem trước file Markdown, với trải nghiệm tương tự Markdown Preview của VS Code. Trọng tâm là file có nhiều công thức toán LaTeX, kích thước tối đa khoảng 1500 dòng.

## 2. Tính năng

- Mở và đọc file .md, hỗ trợ UTF-8 và UTF-8 BOM, LF và CRLF.
- Chế độ Editor và Preview song song, có Live Preview khi chỉnh sửa (debounce 200–300 ms).
- Đồng bộ cuộn hai chiều giữa Editor và Preview.
- Tự cập nhật khi file đổi bên ngoài app. Nếu có chỉnh sửa chưa lưu thì hỏi người dùng.
- Lưu file, có phát hiện xung đột khi file trên đĩa đã đổi.
- Nhiều tab, mỗi tab ở một thư mục khác nhau. Một file chỉ mở ở một tab.
- Markdown: CommonMark, bảng GFM, task list, footnote, strikethrough.
- Code: fenced code block, syntax highlighting, số dòng, nút copy.
- Toán: inline `$...$`, display `$$...$$`, render bằng KaTeX.
- Sơ đồ: Mermaid (flowchart, sequence, class).
- Tài nguyên cục bộ: ảnh và liên kết tương đối.

## 3. Ngoài phạm vi

- Đồng bộ cloud hoặc dịch vụ lưu trữ từ xa.
- Plugin hoặc mở rộng của bên thứ ba.
- Cộng tác thời gian thực.
- File lớn hơn khoảng 1500 dòng. Không cần tối ưu cho quy mô lớn hơn.

## 4. Tiêu chí hoàn thành theo giai đoạn

1. **Markdown Core.** Mọi golden test render đạt, gồm công thức toán. Có test chuẩn hóa line ending và ánh xạ dòng.
2. **Rendering.** KaTeX, Mermaid và ảnh cục bộ hiển thị đúng. Whitelist ammonia giữ được `data-source-line`. Test bảo mật đạt.
3. **Editor và Split Preview.** Live Preview đủ nhanh với file 1500 dòng. Không có lỗi race condition trong test. Cơ chế hủy yêu cầu hoạt động.
4. **Scroll Sync.** Cuộn hai chiều đúng, kể cả với block cao như ma trận lớn hoặc sơ đồ Mermaid. Sai số nằm trong ngưỡng đã định.
5. **Watcher và xung đột.** Xử lý đúng kiểu lưu của VS Code, Notepad và Notepad++. Save với `expected_hash` hoạt động. Phát hiện được thay đổi line ending và BOM bên ngoài.
6. **Multi-tab và đóng gói.** Nhiều tab ở các thư mục khác nhau hoạt động đúng. Không mở trùng file. Đóng tab dọn tài nguyên đầy đủ. Installer chạy trên máy có hoặc không có WebView2 Runtime.

## 5. Yêu cầu đóng gói

- Installer MSI hoặc NSIS qua Tauri bundler.
- Kiểm tra WebView2 Runtime khi cài đặt.
- Phát hành kèm SHA-256.
- Code signing là tùy chọn theo mục tiêu phát hành. Bản cá nhân có thể chưa ký. Bản phát hành rộng cần chứng chỉ ký mã.
- Chữ ký Authenticode khác với khóa ký của Tauri Updater.