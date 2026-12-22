
**Đây là bản thử nghiệm**, chưa dùng cho hồ sơ chính thức.

Bản này thêm ba lệnh thiết kế đường từ bình đồ (Draw > Road), làm theo thứ tự:

- `TRACTUYEN` (`CATTUYEN`): kẻ tim tuyến trên bình đồ có đường đồng mức hoặc điểm cao độ, VNCCad tự rải cọc (Km, H, cọc chi tiết, TĐ/P/TC, cọc địa hình), vẽ trắc dọc tự nhiên có bảng số liệu và trắc ngang tại từng cọc.
- `DUONGDO` (`KEDD`): kẻ đường đỏ bằng PLINE ngay trên trắc dọc, VNCCad vẽ lại trắc dọc với đường cong đứng (R, T, P), cao độ thiết kế, đào/đắp tại cọc, độ dốc dọc.
- `APMCN` (`APTK`): áp mặt cắt điển hình (mặt đường, lề, mái taluy, rãnh đào) lên từng trắc ngang, ra F đào, F đắp và bảng tổng hợp khối lượng đào đắp.

Bình đồ mẫu để thử: `mau/binh_do_mau_duong_dong_muc.dxf` (tim tuyến ở lớp TIM_TUYEN). Hướng dẫn chi tiết trong VNCCAD.md; phiếu test có thêm 4 kịch bản nhóm "Tính năng mới beta.6".

Những gì **chưa kiểm tra**:

- Chưa mở giao diện VNCCad trên một máy Windows thật; bản Windows chỉ được dựng và chạy kiểm thử tự động trên máy chủ GitHub.
- Chưa chạy trên bình đồ khảo sát thật (mới thử trên bình đồ mẫu 37 đường đồng mức).
- Khối lượng đào đắp chưa trừ bóc hữu cơ, vét bùn, đánh cấp, chưa nhân hệ số đầm nén; chưa tính siêu cao, mở rộng trong đường cong; chưa kiểm bán kính đường cong đứng tối thiểu theo TCVN 4054.

Cập nhật: tải VNCCad-0.9.2-beta.6-windows-x64.zip, giải nén đè lên thư mục cũ rồi chạy VNCCad.exe. Gặp lỗi gì, ghi vào PHIEU_TEST.xlsx và gửi lại.
