# agy-guard — Bộ điều phối phiên & giới hạn tài nguyên cho Antigravity

Công cụ viết bằng Rust (~1.1 MB, chạy nền ~4.5 MB RAM) giúp giảm treo, giật lag và nghẽn đĩa khi chạy nhiều phiên Antigravity và nhiều lệnh nền cùng lúc trên Windows.

## Cơ chế hoạt động (2 lớp phối hợp)

1. **Hàng đợi đa phiên công bằng (`PreToolUse` Hook + Wrapper)**
   - Chặn và xếp hàng các lệnh nặng (`pytest`, `cargo`, `npm`, `node`, `python`, `pyinstaller`, `msbuild`, `rg`...) qua hook `PreToolUse` của Antigravity.
   - Giới hạn số lệnh nặng chạy đồng thời toàn máy (mặc định `2`), theo từng phiên (`1`), và **khóa theo từng ổ đĩa** (`D:` HDD = `1`, `E:` SSD không DRAM = `1`, `C:` SSD = `2`).
   - Tự inject biến môi trường giảm đa luồng nội bộ (`CARGO_BUILD_JOBS`, `RAYON_NUM_THREADS`, `OMP_NUM_THREADS`, `NODE_OPTIONS=--max-old-space-size=...`).
   - Fail-open: nếu daemon tắt hoặc ở chế độ `Paused`, mọi lệnh đi thẳng không ảnh hưởng Antigravity.

2. **Giới hạn tài nguyên cấp nhân Windows (Job Object + OS Watchdog)**
   - Tự động chuyển 3 tầng theo tải thực tế (**Solo → Balanced → Strict**) và áp dụng **tức thì** lên cả các lệnh đang chạy dở lẫn toàn bộ tiến trình con dưới `language_server.exe` (không bao giờ bóp `Antigravity.exe` UI, `explorer.exe`, `dwm.exe`):
     - **CPU**: `JobObjectCpuRateControlInformation` (Hard Cap 85% / 55% / 35%) + **CPU Affinity** (chừa 2 / 4 / 6 luồng sạch cho Windows) + **CPU Priority** (`BelowNormal` / `Idle`).
     - **Đọc/Ghi đĩa**: `SetIoRateControlInformationJobObject` theo từng ổ đĩa (`\Device\HarddiskVolumeX`) — cắt băng thông đọc/ghi trực tiếp (ổ `D:` 50 / 18 / 8 MB/s; ổ `E:` 120 / 35 / 15 MB/s; ổ `C:` ∞ / 80 / 30 MB/s) + hạ **I/O Priority** (`Low` / `VeryLow`).
     - **RAM**: Trần commit RAM per-job (`6 GB / 4 GB / 2.5 GB`), hạ **Memory Priority** (`Low` / `VeryLow`) để ưu tiên giữ RAM cho ứng dụng của bạn, và tự dọn Working Set khi RAM máy ≥ 78%.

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
