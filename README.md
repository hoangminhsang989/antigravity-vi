# antigravity-vi

Công cụ **Việt hóa giao diện** và **hiển thị Quota / Context Ring / Tốc độ & Chi phí phiên** trực tiếp trên ứng dụng **Antigravity Desktop** (Windows), giữ nguyên kiến trúc patch `app.asar` gọn nhẹ (không cần cổng debug CDP hay sidecar chạy nền).

## Tính năng chính

- **Việt hóa giao diện chuẩn ngữ cảnh (VI / EN):**
  - Từ điển mở rộng với **2.240+ mục dịch**, **110+ placeholder** và **155 mẫu câu động** (tích hợp từ `agy-powertools`), hỗ trợ đầy đủ định dạng thời lượng tiếng Việt (`ngày`, `giờ`, `phút`, `giây`).
  - **Lọc ngữ cảnh thông minh:** bảo vệ nội dung hội thoại, khối mã nguồn, trình soạn thảo Monaco/CodeMirror, Diff, Terminal và tên dự án khỏi bị dịch nhầm; phân biệt nhãn chỉ dịch trong menu hoặc nút bấm (`menuOnlyLabels` / `controlOnlyLabels`) và tự dọn DOM đã ngắt kết nối tránh rò rỉ bộ nhớ.
  - Nút chuyển nhanh ngôn ngữ **`🌐 VI`** / **`🌐 EN`** ở góc dưới bên phải hoặc phím tắt **`Ctrl+Shift+L`**.
- **Panel Quota & Telemetry phiên (`📊 Quota & Phiên`):**
  - Hiển thị ngay phía trên nút **Cài đặt** trong thanh bên:
    - Hạn mức còn lại theo nhóm **Gemini** (`Tuần`, `5h`) và **Claude & GPT** (`Tuần`, `5h`) kèm thời gian reset tiếng Việt (`4ng 5g`, `4g 28p`).
    - **Vòng tròn Context (Context Ring SVG)** hiển thị token đang dùng / context window (`%` đổi màu cảnh báo ở mức `80%` và `95%`).
    - **Thống kê phiên trực tiếp:** tỷ lệ **Cache Hit (%)**, tốc độ sinh token (**`tok/s`** lọc bỏ burst xả buffer cuối luồng), **chi phí API tham chiếu ước tính (`~$`)** và số request; rê chuột để xem thêm **Peak `tok/s`**, **TTFT trung bình**, **Model time** và số lần nén context (**compactions**).
  - Cơ chế **cache metadata theo `stepCount:lastModifiedTime`** trong tiến trình chính giúp tránh gọi lại `GetCascadeTrajectoryGeneratorMetadata` khi cuộc trò chuyện không đổi, giảm tải tối đa trên các hội thoại dài.
- **Bố cục gọn (Compact Layout):**
  - Nút **`⊟`** ngay trên tiêu đề panel cho phép bật/tắt chế độ thu gọn giãn dòng (`line-height: 1.4`) và khoảng cách khối chat giống `agy-powertools`.
- **Tự động giữ patch sau khi Antigravity cập nhật:**
  - Task `AntigravityViAutoPatch` kiểm tra mỗi 10 phút và tự động patch lại `app.asar` ngay khi Antigravity đóng.
  - Nút tắt Desktop **Việt hóa Antigravity** (`patch-now.cmd` + `vi-antigravity.ico`) giúp đóng, patch lại và mở lại Antigravity chỉ bằng 1 cú đúp chuột.

## Yêu cầu

- Windows 10 / 11
- [Node.js](https://nodejs.org/) (đã có `node` trong `PATH`)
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

Nếu chỉ muốn chạy patch ngay thủ công, mở tệp `patch-now.cmd` (hoặc bấm đúp shortcut **Việt hóa Antigravity** ngoài Desktop).

## Kiểm tra trạng thái & gỡ cài đặt

```powershell
# Kiểm tra app.asar đã được patch chưa
node .\patch-antigravity.mjs --check

# Khôi phục app.asar gốc từ app.asar.orig
node .\unpatch-antigravity.mjs
```

## Cấu trúc thư mục

- `patch-antigravity.mjs`: đọc/vá `dist/main.js` và `dist/preload.js` trong `app.asar`, tự sao lưu `app.asar.orig`, xử lý RPC Quota/Context/Tốc độ/Chi phí kèm cache.
- `unpatch-antigravity.mjs`: khôi phục `app.asar` gốc từ `app.asar.orig`.
- `vi-inject.js`: script tiêm vào renderer xử lý Việt hóa DOM lọc ngữ cảnh, nút `VI/EN`, bố cục gọn `⊟`, panel Quota, Context Ring, Cache Hit, tốc độ và chi phí.
- `vi-dict.json`: từ điển Việt hóa (`exact`, `placeholders`, `patterns`).
- `patch-now.cmd`: đóng `Antigravity.exe`, chạy patch và mở lại ứng dụng.
- `auto-patch.ps1`: script kiểm tra định kỳ để tự patch lại sau khi Antigravity cập nhật.
- `install.ps1`: thiết lập Task Scheduler và tạo nút tắt **Việt hóa Antigravity** ngoài Desktop.
- `vi-antigravity.ico`: biểu tượng riêng cho nút tắt Desktop.
