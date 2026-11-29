# antigravity-vi

<!-- plugin-badges:start -->
![Version](https://img.shields.io/badge/version-2.16.11-blue)
![License](https://img.shields.io/badge/license-MIT-green)
<!-- plugin-badges:end -->

Bộ **Việt hóa giao diện & nâng cấp toàn diện Antigravity Desktop** bằng cách tích hợp đầy đủ toàn bộ dữ liệu và tính năng từ [`agy-powertools`](https://github.com/nhattuan612/agy-powertools) trực tiếp vào tiến trình Electron của Antigravity thông qua cơ chế patch `app.asar` gọn nhẹ — **không cần `--remote-debugging-port=0`, không cần sidecar chạy cổng riêng**.

## Điểm nổi bật & tính năng đã tích hợp

1. **Việt hóa mặc định & đa ngôn ngữ (`lib/locales/*.mjs` + `vi-extras.json`):**
   - Mặc định mở bằng **Tiếng Việt (`vi`)**, hỗ trợ chuyển đổi trực tiếp **10 ngôn ngữ** (`vi`, `en`, `zh-CN`, `zh-TW`, `fr`, `ja`, `ko`, `de`, `es`, `ru`) ngay trong Cài đặt hoặc nút chuyển nhanh.
   - Bản dịch theo ngữ cảnh (Sidebar, Cài đặt, Swarm Board, thanh lệnh `/`, hộp thoại, tooltip) và bảo vệ nội dung hội thoại, code editor, terminal, diff khỏi bị dịch nhầm.
2. **Telemetry & Context trực tiếp trên ô nhập liệu:**
   - **Vòng tròn Context (Context Ring SVG)** hiển thị chính xác mức sử dụng token, ngưỡng cảnh báo và số lần nén context.
   - **Tỷ lệ Cache Hit (%)**, **tốc độ sinh token (`tok/s`)**, **TTFT**, **chi phí API tham chiếu** và **Hạn mức Quota (5h / Tuần)** ngay trên thanh tiêu đề & Composer (kèm **Quota Halo** và **WebGL Border Beam**).
3. **Bảng điều khiển hmstoolantigravity-vi 53 tuần & Phiên làm việc:**
   - Thống kê sử dụng 53 tuần (gồm cả Antigravity Desktop & Antigravity CLI SQLite), phát hiện bất thường cache, bảng request/lỗi chi tiết, **giá API trực tiếp (standard / promo)** và biểu đồ phân bổ theo model.
4. **Quy trình trò chuyện nâng cao:**
   - **Tách nhánh (Fork)** và **chỉnh sửa tin nhắn tại chỗ (In-place Message Edit)** ngay trên dòng chat.
   - **Tiến độ tác vụ (`task.md`) & Subagents** hiển thị tổng quan kèm telemetry từng subagent.
   - **Tìm kiếm toàn văn lịch sử hội thoại** (prompt, trả lời, code block, lệnh shell).
   - **Menu chuột phải cho tệp**, **kéo thả thư mục vào thanh bên** mở nhanh project, **kéo thả tệp dung lượng lớn (>20 MB)** thành tham chiếu `@mention`, **tô màu bong bóng tin nhắn**, **dán lệnh SSH** và **chọn font hệ thống**.
   - **Thanh bên thông báo luồng đang chạy**, gom nhóm phiên đang chạy và đếm badge chưa đọc.
5. **Quản lý Đa tài khoản & Non-TUN App Proxy:**
   - Chuyển đổi nhiều tài khoản an toàn qua **OS Credential Vault** (Windows Credential Manager), xem trước quota 5h/tuần từng tài khoản và tự động gợi ý chuyển khi cạn hạn mức.
   - Cấu hình **HTTP / HTTPS / SOCKS5 / SOCKS5h Proxy** riêng cho Antigravity và Language Server, tự áp dụng ngay từ lúc khởi động `app.asar` hoặc khởi chạy lại không cần cờ debug.
6. **Tự động giữ patch sau cập nhật Antigravity:**
   - Desktop shortcut **Việt hóa Antigravity** (`patch-now.cmd` + `vi-antigravity.ico`) và task `AntigravityViAutoPatch` giữ nguyên sau mỗi lần cập nhật ứng dụng.

## Yêu cầu

- Windows 10 / 11
- [Node.js](https://nodejs.org/) (`>= 22.13`) trong `PATH`
- Antigravity Desktop cài tại `%LOCALAPPDATA%\Programs\antigravity`

## Cài đặt nhanh

```powershell
git clone https://github.com/hoangminhsang989/antigravity-vi.git "$env:USERPROFILE\.antigravity-vi"
cd "$env:USERPROFILE\.antigravity-vi"
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Tuỳ chọn khi chạy `install.ps1`:
- `-PatchNow`: đóng `Antigravity.exe` (nếu đang mở), patch `app.asar` và khởi động lại ngay.
- `-SkipShortcut`: không tạo shortcut ngoài Desktop.
- `-SkipTasks`: không đăng ký Windows Task Scheduler.

## Kiểm tra, gỡ patch & chạy test

```powershell
# Kiểm tra trạng thái patch của app.asar
node .\patch-antigravity.mjs --check

# Đóng Antigravity, patch lại bản mới nhất (V11) và mở lại
.\patch-now.cmd

# Khôi phục app.asar gốc từ app.asar.orig
node .\unpatch-antigravity.mjs

# Chạy toàn bộ bộ test
node --test tests/*.test.mjs
```

## Bản quyền & Ghi nhận

- Toàn bộ các module lõi của Powertools (`lib/`, `ui/`, `scripts/`, `assets/`, `locales/`, `tests/`, `docs/`) được tích hợp và đồng bộ từ [`agy-powertools`](https://github.com/nhattuan612/agy-powertools) (phát triển trên nền tảng `WhiteBr1ck/agy-powertools`), phát hành theo [Giấy phép MIT](LICENSE).
- Cầu nối Electron Main/Preload (`lib/electron-bridge.mjs`, `patch-antigravity.mjs`) giúp chạy toàn bộ bộ tính năng mà không cần mở `--remote-debugging-port=0` hay sidecar riêng.
