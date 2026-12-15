
**Đây là bản thử nghiệm**, chưa dùng cho hồ sơ chính thức.

Bản này sửa lỗi mở file DWG/DXF lớn:

- File từ 2 MB trở lên được đọc trong nền: giữa cửa sổ hiện "Đang mở … giây", cửa sổ không còn đứng im ("Not Responding"), các bản vẽ khác vẫn dùng được.
- Mở nhanh hơn và tốn ít bộ nhớ hơn. Thử với một mặt bằng tổng thể 26 MB: 8,0 giây xuống 5,5 giây, bộ nhớ đỉnh 2,9 GB xuống 1,7 GB (đo trên máy chủ, máy văn phòng có thể chậm hơn).
- Khung OLE (bảng Excel, ảnh Word nhúng trong bản vẽ) không được đọc vì VNCCad chưa hiển thị chúng.

Những gì **chưa kiểm tra trên Windows thật**:

- Chưa mở giao diện VNCCad trên một máy Windows thật. Bản Windows chỉ được dựng và chạy kiểm thử tự động trên máy chủ GitHub.
- Trợ lý AI chưa gọi dịch vụ AI trả phí thật.
- Chưa thử lưu khóa AI vào Windows Credential Manager trên máy thật.

Cập nhật: tải VNCCad-0.9.2-beta.5-windows-x64.zip, giải nén đè lên thư mục cũ rồi chạy VNCCad.exe. Gặp lỗi gì, ghi vào PHIEU_TEST.xlsx và gửi lại.
