# agy-guard — Bộ điều phối phiên & giới hạn tài nguyên cho Antigravity

Công cụ viết bằng Rust (~1.1 MB, chạy nền ~4.5 MB RAM) giúp giảm treo, giật lag và nghẽn đĩa khi chạy nhiều phiên Antigravity và nhiều lệnh nền cùng lúc trên Windows.

## Cơ chế hoạt động (2 lớp phối hợp)

1. **Chạy song song tất cả + Tự chia đều tốc độ (`PreToolUse` Hook + Wrapper)**
   - Mặc định **không xếp hàng chặn lệnh** (`queue_enabled: false`) — mọi tác vụ nặng (`pytest`, `cargo`, `npm`, `node`, `python`, `pyinstaller`, `msbuild`, `rg`...) từ mọi phiên đều **chạy song song ngay lập tức**, không bị kẹt chờ tiến trình khác.
   - Tự động chia đều ngân sách tốc độ CPU % và băng thông đĩa MB/s theo số tác vụ **thực sự đang ăn tải** (`share_speed_budget: true`, bỏ qua các tiến trình đang ngủ ở 0% CPU).
   - Tự inject biến môi trường giảm đa luồng nội bộ (`CARGO_BUILD_JOBS`, `RAYON_NUM_THREADS`, `OMP_NUM_THREADS`, `NODE_OPTIONS=--max-old-space-size=...`).
   - Có thể bật lại chế độ xếp hàng giới hạn slot bất cứ lúc nào trên tab *Cấu hình hạn mức (Live)* trong Dashboard.
   - Fail-open: nếu daemon tắt hoặc ở chế độ `Paused`, mọi lệnh đi thẳng không ảnh hưởng Antigravity.

2. **Giới hạn tài nguyên cấp nhân Windows (Work-Conserving Job Object + OS Watchdog)**
   - Tự động chuyển 3 tầng theo tải **bền vững** thực tế (**Solo → Balanced → Strict**, chỉ siết khi CPU ≥ 82%/93% kéo dài ≥ 3 giây kèm nhóm tool ăn ≥ 20–25% CPU, hoặc RAM ≥ 82%/90%, hoặc ≥ 6/10 tác vụ nặng cùng lúc — bỏ qua đọc cache trên RAM để không báo giả nghẽn đĩa):
     - **CPU (Work-Conserving):** `JobObjectCpuRateControlInformation` (trần tổng 98% / 90% / 82%, tự động cho phép mỗi job **mượn toàn bộ CPU nhàn rỗi** từ các job anh em không dùng tới thay vì chia cứng `cap/N`, chỉ chia đều về sàn tối thiểu 25%/job khi mọi job cùng ăn CPU hết công suất) + **CPU Affinity** (dùng đủ 100% luồng ở Solo, chỉ chừa 1 luồng ở Balanced/Strict) + **CPU Priority** (`Normal` / `BelowNormal`).
     - **Đọc/Ghi đĩa (Work-Conserving):** `SetIoRateControlInformationJobObject` theo từng ổ đĩa (`\Device\HarddiskVolumeX`) — không bóp SSD `C:`/`E:` ở Solo/Balanced, chỉ giới hạn HDD `D:` (120 / 75 / 40 MB/s) và tự mượn băng thông thừa giữa các job trên cùng ổ.
     - **RAM:** Trần commit rộng (`12 GB / 8 GB / 6 GB` per-job), giữ `Memory Priority = Normal` ở cả 3 tầng để tận dụng tối đa RAM trống, không bao giờ xóa Working Set của tiến trình đang chạy (chỉ tự dọn cho tiến trình đang ngủ khi RAM máy ≥ 88%).

## Cài đặt & Cách dùng nhanh

- **Build lần đầu + cài plugin hook + bật daemon + khay hệ thống + tự khởi động cùng Windows**:
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\start-guard.ps1 -Build -InstallPlugin -WithTray -InstallStartup
  ```
- **Mở Dashboard điều khiển trực tiếp**: `http://127.0.0.1:47890`
- **Khởi chạy daemon + biểu tượng khay (System Tray)**:
  ```powershell
  .\start-guard.ps1 -WithTray
  ```
- **Bật tự khởi động cùng Windows**:
  ```powershell
  .\start-guard.ps1 -WithTray -InstallStartup
  ```
- **Gỡ tự khởi động cùng Windows**:
  ```powershell
  .\start-guard.ps1 -RemoveStartup
  ```
- **Xem trạng thái / đổi chế độ nhanh qua CLI**:
  ```powershell
  .\target\release\agy-guard.exe status
  .\target\release\agy-guard.exe mode auto
  .\target\release\agy-guard.exe mode balanced
  .\target\release\agy-guard.exe mode strict
  .\target\release\agy-guard.exe mode paused
  ```
- **Cài / gỡ plugin hook Antigravity**:
  ```powershell
  .\target\release\agy-guard.exe install-plugin
  .\target\release\agy-guard.exe uninstall-plugin
  ```
- **File cấu hình**: `config.json` nằm ngay trong thư mục `tools/agy-guard/` (tự sinh khi chạy lần đầu, hoặc sửa trực tiếp trên tab *Cấu hình hạn mức (Live)* trong Dashboard).
