# manix: baseline và kế hoạch core

25/12/2026. Gốc: Godot `4.8-stable` (`6b1d992`), chưa sửa mã engine. **[thử]** = đã chạy trên bản build này, **[đọc]** = chỉ đọc mã nguồn hoặc tài liệu.

**Đề xuất chính:** viết core bằng GDScript và một công cụ dòng lệnh, chưa thêm C++. Nhờ vậy ta dùng được template Android/iOS dựng sẵn của Godot (giống Build Support của Unity), khỏi tự build.

## 1. Baseline [thử]

Editor macOS arm64 build xong trong **7 phút 2 giây** (6 job, máy đang bận). File chạy 122 MB, thư mục `bin/` 741 MB, phiên bản `4.8.stable.custom_build.6b1d9928d`. Một project nhỏ đã import và chạy headless được. Venv cần `scons` và `zstandard`. Lệnh: `scons platform=macos arch=arm64 target=editor vulkan=no accesskit=no angle=no scu_build=yes -j6`.

## 2. AI agent làm được gì khi không mở GUI

| Việc | Kết quả |
|---|---|
| Tạo, sửa scene | [thử] Được: sửa thẳng file `.tscn` (dạng text), bằng script, hoặc qua plugin trong editor headless |
| Import, chạy, test | [thử] Được. Project mới phải `--import` trước. Không có sẵn test runner cho game |
| Chụp ảnh, quay từng khung hình | [thử] Chỉ khi có cửa sổ. `--headless` không vẽ hình, script chờ khung hình sẽ treo |
| Bấm nút giả lập | [thử] Được, kể cả headless |
| Soi game đang chạy | [thử] Được qua `--remote-debug`: đọc cây node, sửa biến, chụp ảnh, nhận lỗi kèm dòng. Phải tự viết client |
| Kiểm lỗi script | [thử] Được qua `--check-only` hoặc language server |
| Export | [thử] Ra `.pck` và chạy lại được. macOS, iOS, Android dừng vì thiếu template |

**Chỗ agent dễ bị lừa [thử]:** trên macOS headless, script sai cú pháp hoặc scene không tồn tại vẫn trả mã thoát 0 ("thành công"), vì `platform/macos/os_macos.mm` bỏ qua kết quả khởi động. Lỗi script lúc game chạy cũng trả 0. Công cụ của ta phải đọc log.

## 3. Core gồm gì, theo thứ tự ưu tiên

| # | Phần | Đặt ở đâu |
|---|---|---|
| 1 | **Lệnh `manix`**: `new`, `check`, `test`, `run`, `shot`, `inspect`. Trả JSON, mã thoát đúng, có giới hạn thời gian | Script Python + addon GDScript |
| 2 | **Project mẫu** và `AGENTS.md` ghi luật cho agent | GDScript |
| 3 | **Test runner**: test logic, chạy scene, so ảnh | Addon GDScript |
| 4 | **Export** Android/iOS bằng một lệnh | Script Python |
| 5 | **Khung game mobile**: chuyển màn, save, âm thanh, pool, safe area | Addon GDScript, chỉ thêm khi game cần |
| 6 | **Tên và logo** | Patch nhỏ vào file Godot |
| 7 | **Module C++** cho chỗ nóng | Chỉ khi đo trên điện thoại thật thấy GDScript không kịp |

Mọi thứ của ta nằm trong thư mục `manix/` ở gốc repo, Godot không có thư mục này nên không xung đột. Module C++ sau này đặt ở `manix/modules`, build bằng tùy chọn `custom_modules=` có sẵn [đọc]. Lỗi mã thoát thì gửi bản sửa cho Godot, không giữ patch riêng.

## 4. Mở game mới

Mỗi game là **một repo riêng**. Clone manix, build editor, rồi `manix new ../tower-defense` chép project mẫu và addon sang, ghi lại phiên bản manix. `check` và `test` phải xanh ngay từ đầu; `manix update` lấy core mới về sau. Project mẫu có renderer Mobile, một màn chơi thử, một test, preset export và màn hình giấy phép. Với người quen Unity: scene kiêm luôn prefab, autoload giống singleton, Resource giống ScriptableObject.

## 5. Lấy bản Godot mới

- Merge tag ổn định vào `main`, không rebase. Mỗi patch vào file Godot ghi một dòng trong `docs-manix/patches.md`.
- **Bản vá 4.8.x:** nhẹ. [thử] Lấy nhánh `4.8` (hơn ta 23 commit) vào một clone shallow tạm: thêm chưa tới 1 MB và tìm đúng gốc chung. Chưa thử khi có xung đột.
- **Bản lớn 4.9:** cần nhiều lịch sử. [thử] Tải `master` 50 giây được 145 MB, chưa xong thì dừng. Repo Godot khoảng 2 GB.
- Sau khi merge: build, chạy test của project mẫu, tải template đúng phiên bản, export thử.

## 6. Tên, logo, giấy phép

- **Đổi:** `name`, `short_name` trong `version.py`; icon, splash, logo của editor; `Info.plist`.
- **Không đổi:** tên class, `project.godot`, macro `GODOT_*`. Đổi hàng loạt sẽ làm mọi lần merge khó.
- **Phải giữ [đọc]:** `LICENSE.txt`, `COPYRIGHT.txt`, `AUTHORS.md`, bản quyền đầu file. Mỗi game kèm giấy phép MIT của Godot và thông báo của thư viện bên thứ ba.
- **Thương hiệu [đọc]:** [Godot Foundation](https://godot.foundation/policies-and-procedures/trademark-policy) cấm đặt tên Godot cho engine thương mại và cấm lấy logo Godot làm logo của mình. Ghi "made with Godot Engine" thì được.

## 7. Android và iOS

- **Còn thiếu cho cả hai:** template 4.8 (file tải 1,3 GB, chỉ giữ phần cần).
- **Android thiếu:** JDK 17 (đang có 8), command-line tools, build-tools 36.1.0, platform android-36, keystore. File AAB cho Google Play cần thêm build Gradle; tài liệu còn liệt kê NDK 29, cỡ 2,4 GB nếu tương đương bản của Unity.
- **iOS:** đã có Xcode 27.1 và một chứng chỉ Apple Development. Cần Team ID, bundle ID và tài khoản Apple Developer trả phí để lên App Store (chưa rõ Daniel có chưa). Simulator chỉ chạy renderer Compatibility [đọc], nên cần iPhone thật.
- **Nếu sau này game có C++** thì phải tự build template: Android trên PC Windows, iOS bắt buộc máy Mac. Runner GitHub tiêu chuẩn [miễn phí cho repo public](https://docs.github.com/billing/managing-billing-for-github-actions/about-billing-for-github-actions) như repo hiện tại, nhưng kế hoạch không dựa vào đó. Nên tắt CI có sẵn của Godot bằng biến `DISABLE_GODOT_CI`.

## 8. Daniel cần quyết

1. **Core chỉ GDScript, chưa có C++?** Đề xuất: đồng ý.
2. **Mỗi game một repo riêng?** Đề xuất: đồng ý, để cập nhật engine và game độc lập.
3. **Làm phần 1 đến 3 trước, khung mobile rút ra từ tower defense?** Đề xuất: đồng ý.
4. **Tower defense 2D hay 3D, dọc hay ngang?** Đề xuất: 2D, dọc. Project mẫu phụ thuộc vào câu này.
5. **Khi nào lên 4.9?** Đề xuất: sau khi game đầu tiên phát hành; trước đó chỉ lấy bản vá 4.8.x.
6. **Giữ tên "manix" khi công khai?** Manix cũng là nhãn hiệu bao cao su của Ansell. Đề xuất: dùng nội bộ, tra cứu nhãn hiệu trước khi quảng bá. Cần logo riêng.
7. **Cho cài JDK 17, Android SDK và template lên Mac này (còn khoảng 11 GB)?** Đề xuất: cài phần APK trước, dọn ổ đĩa rồi mới thêm NDK và Gradle.
8. **GitHub:** Daniel thêm scope `workflow` cho token để push được. Nhánh mặc định đang là `master`, đề xuất đổi sang `main`.
