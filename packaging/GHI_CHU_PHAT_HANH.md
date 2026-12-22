**Đây là bản thử nghiệm**, chưa dùng cho hồ sơ chính thức.

Bản này thêm năm cải tiến, nối tiếp TRACTUYEN, DUONGDO, APMCN của bản beta.6:

- `DANTO` (Draw > Road): dàn trắc dọc, trắc ngang và bảng khối lượng vào các tờ khổ A3/A1 có khung tên Công ty Cổ phần Xây dựng Việt Nguyên, số tờ và tên bản vẽ theo lý trình. Lệnh `PUBLISH` in tất cả ra một file PDF.
- `XUATCOC` (Draw > Road): xuất bảng cọc (lý trình, tọa độ X, Y, cao độ tự nhiên, thiết kế, đào đắp, F đào, F đắp) và bảng khối lượng ra file Excel.
- Hộp thoại nhập thông số có hình xem trước cho `MCNDH`, `VNCAU`, `THEPDAM`, `THEPBE`: đổi số là thấy hình, bấm "Vẽ vào bản vẽ".
- Giao diện tiếng Việt mặc định (menu, bộ công cụ, bảng thuộc tính, thanh trạng thái). Đổi sang tiếng Anh ở Cửa sổ > Giao diện tiếng Việt / English. Tên lệnh gõ vẫn như cũ.
- Ổn định: bản web tự lưu được bản vẽ lớn hơn 5 MB; thêm Trợ giúp > Gom thông tin báo lỗi, tạo file zip để gửi kèm khi báo lỗi.

Thử với bình đồ mẫu `mau/binh_do_mau_duong_dong_muc.dxf`: TRACTUYEN, DUONGDO, APMCN rồi DANTO và XUATCOC. Hướng dẫn chi tiết trong VNCCAD.md; phiếu test có thêm các kịch bản nhóm "Tính năng mới beta.7".

Những gì **chưa kiểm tra**:

- Chưa mở giao diện VNCCad trên một máy Windows thật; bản Windows chỉ được dựng và chạy kiểm thử tự động trên máy chủ GitHub.
- Chưa in ra máy in giấy; tự lưu bản web chưa thử với bản vẽ lớn trong trình duyệt thật.
- Một số hộp thoại cũ còn chữ tiếng Anh.

Chưa làm trong bản này: tăng tốc LISP với danh sách dài, đọc DWG trong tiến trình riêng.

Cập nhật: tải VNCCad-0.9.2-beta.7-windows-x64.zip, giải nén đè lên thư mục cũ rồi chạy VNCCad.exe. Gặp lỗi gì, dùng Trợ giúp > Gom thông tin báo lỗi, ghi vào PHIEU_TEST.xlsx và gửi lại.
