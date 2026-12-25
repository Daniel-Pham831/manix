# manix: baseline và kế hoạch core

25/12/2026. Gốc: Godot `4.8-stable` (`6b1d992`), chưa sửa file nào của Godot. **[thử]** = đã chạy trên bản build này, **[đọc]** = chỉ đọc mã nguồn hoặc tài liệu.

**Đã chốt:** Godot làm nền, Rust làm ngôn ngữ chính, vì kiểu dữ liệu buộc AI agent làm đúng. **Chưa chốt:** code game nối vào Godot bằng cách nào. Daniel muốn 95% code, kể cả UI, vá được mà không cần build lại lên store; thư viện Rust native không vá được như vậy trên iOS và Android. Phần này đang được nghiên cứu.

## 1. Đã chứng minh được gì

| Việc | Kết quả |
|---|---|
| Editor macOS arm64 | [thử] Build 7 phút, file chạy 122 MB |
| Crate `godot` 0.5.6 (API tới 4.7) trên bản 4.8 này | [thử] Chạy được, có và không có cửa sổ: node Rust, signal có kiểu, scene |
| Android arm64 | [thử] Ra APK 60 MB có thư viện Rust, ký bằng khóa debug, đúng chuẩn trang 16 KB |
| iOS arm64 | [thử] Ra project Xcode, build xong khi tắt ký, thư viện Rust nằm trong app |
| Template export chính thức của Godot | [thử] Đủ dùng ở chế độ debug, không cần tự build |
| **Chạy trên điện thoại thật** | **Chưa thử, cả Android lẫn iOS** |

Thời gian build Rust: lần đầu khoảng 65 giây, sửa một dòng khoảng 0,5 giây (debug, macOS). Bản release cho điện thoại lần đầu khoảng 4,5 phút khi build hai nền tảng cùng lúc; thư viện nặng 5,8 MB (Android) và 4,3 MB (iOS). Thư mục build chung 2,9 GB cho cả ba nền tảng ở chế độ debug.

## 2. Bẫy đã gặp, và cách `manix` xử lý

- **Godot trả mã thoát 0 dù có lỗi** (macOS, headless): `manix` đọc log, không tin mã thoát.
- **Godot 4.8 crash khi `--import` gặp extension lần đầu:** `manix` ghi sẵn `.godot/extension_list.cfg`, nên không còn crash.
- **Viết sai tên thuộc tính trong scene thì Godot lặng lẽ bỏ qua:** `manix check` so tên với danh sách class thật.
- **Hai bản sao của một game dùng chung thư mục build thì Cargo lấy nhầm kết quả của nhau:** `manix` tách riêng phần code của từng bản.
- **Editor đang mở trên macOS vẫn chạy code Rust cũ sau khi build lại:** phải mở lại editor. Chưa có cách tránh.

## 3. Core gồm gì, theo thứ tự ưu tiên

| # | Phần | Trạng thái |
|---|---|---|
| 1 | **Lệnh `manix`** (Rust): `new`, `check`, `test`, `run`, `play`, `shot`, `inspect`, `export`, `doctor`. In JSON, có giới hạn thời gian | Xong |
| 2 | **Project mẫu** và `AGENTS.md`. Luật chơi nằm trong crate `rules`, không phụ thuộc Godot | Xong, cố ý giữ mỏng |
| 3 | **Test**: `cargo test` cho luật chơi; test scene trong engine thật. `manix play` cho agent tự chơi, so ảnh và quay phim. Không mở cửa sổ, không chiếm focus, không phát tiếng (xem `manix/PLAY.md`) | Xong |
| 4 | **Lớp nối với Godot**: node, UI, cách vá code | **Chưa quyết** |
| 5 | **Khung game mobile**: chuyển màn, save, âm thanh, pool, safe area, màn hình giấy phép | Chờ mục 4 |
| 6 | **Tên và logo** | Patch nhỏ vào file Godot, chưa làm |

`manix check` bắt được lỗi biên dịch, cảnh báo clippy, scene trỏ tới class, file, thuộc tính hoặc method không có, lỗi Godot có mã thoát 0, scene bị treo, và GDScript chưa khai báo lý do. Mỗi loại có một test cố ý làm hỏng. Hiện chưa có dòng GDScript nào.

Mọi thứ nằm trong `manix/` và `docs-manix/`, Godot không có hai thư mục này nên không xung đột khi merge.

## 4. Mở game mới

Mỗi game là **một repo riêng**. Clone manix, build editor, rồi chạy `manix new ../ten-game`. Với người quen Unity: scene kiêm luôn prefab, autoload giống singleton, Resource giống ScriptableObject, crate giống assembly definition.

## 5. Lấy bản Godot mới

- Merge tag ổn định vào `main`, không rebase. Nếu có patch vào file Godot, ghi vào `docs-manix/patches.md`.
- **Bản vá 4.8.x:** nhẹ. [thử] Lấy nhánh `4.8` vào clone shallow: thêm chưa tới 1 MB, tìm đúng gốc chung. Chưa thử khi có xung đột.
- **Bản lớn 4.9:** cần nhiều lịch sử. [thử] Tải `master` 50 giây được 145 MB, chưa xong thì dừng. Phải chờ `godot-rust` chạy được với bản đó.
- `manix play` dùng `--embedded`, chế độ nội bộ của editor, nên bản Godot mới có thể đổi nó. `manix/test.sh` có test canh focus và cửa sổ.
- Sau khi merge: build, chạy `manix/test.sh`, tải template đúng phiên bản, export thử.

## 6. Tên, logo, giấy phép

- **Đổi:** `name`, `short_name` trong `version.py`; icon, splash, logo của editor; `Info.plist`. **Không đổi:** tên class, `project.godot`, macro `GODOT_*`.
- **Phải giữ [đọc]:** `LICENSE.txt`, `COPYRIGHT.txt`, `AUTHORS.md`, bản quyền đầu file. Mỗi game kèm giấy phép của Godot, của thư viện bên thứ ba và của các crate Rust. `godot-rust` dùng MPL 2.0: game vẫn đóng mã được, nhưng nếu sửa chính `godot-rust` thì phải công bố phần sửa.
- **Thương hiệu [đọc]:** [Godot Foundation](https://godot.foundation/policies-and-procedures/trademark-policy) cấm đặt tên Godot cho engine thương mại và cấm lấy logo Godot làm logo của mình. Ghi "made with Godot Engine" thì được.

## 7. Android và iOS

- **Android:** NDK 27 và JDK 17 của Unity dùng được. SDK của Unity thiếu `build-tools/36.1.0` và `cmdline-tools/latest`, nên hai gói này được cài riêng cho manix. File AAB cho Google Play cần thêm build Gradle và khóa release, chưa thử.
- **iOS:** cần Team ID, và tài khoản Apple Developer trả phí để lên App Store. Simulator chỉ chạy renderer Compatibility [đọc], nên cần iPhone thật.
- `manix doctor` báo máy còn thiếu gì. Kế hoạch không dựa vào GitHub Actions.

## 8. Daniel cần quyết

1. **Lớp nối với Godot và cách vá code?** Chờ kết quả nghiên cứu. Đề xuất: chưa viết hệ thống hay UI nào trước khi chốt.
2. **Thử trên điện thoại thật khi nào?** Đề xuất: ngay sau câu 1, Android trước vì không cần tài khoản trả phí. Đây là rủi ro lớn nhất còn lại.
3. **Tower defense 2D hay 3D, dọc hay ngang?** Đề xuất: 2D, dọc.
4. **Khi nào lên 4.9?** Đề xuất: sau khi game đầu tiên phát hành; trước đó chỉ lấy bản vá 4.8.x.
5. **Giữ tên "manix" khi công khai?** Manix cũng là nhãn hiệu bao cao su của Ansell. Đề xuất: tra cứu nhãn hiệu trước khi quảng bá. Cần logo riêng.
