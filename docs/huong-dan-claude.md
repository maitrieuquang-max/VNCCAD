# Cho Claude vẽ trong VNCCad

VNCCad có sẵn một máy chủ MCP, nên ứng dụng Claude Desktop có thể gõ lệnh, chạy LISP, đọc bản
vẽ, xem hình và lưu tệp DWG/PDF ngay trong cửa sổ VNCCad đang mở.

## Cài một lần

1. Cài ứng dụng Claude Desktop và đăng nhập.
2. Mở VNCCad (bản Windows), chọn **Tools > Kết nối Claude…** (hoặc nút bong bóng chat trên thanh
   công cụ, hoặc gõ `CLAUDE` ở dòng lệnh).
3. Bấm **Cài vào Claude Desktop**. VNCCad thêm mục `vnccad` vào tệp cấu hình của Claude Desktop
   (giữ nguyên các mục khác, lưu bản cũ thành `claude_desktop_config.json.bak`).
4. Thoát hẳn Claude Desktop (cả biểu tượng ở khay hệ thống) rồi mở lại.

Không có giao diện? Chạy `vnccad-cli mcp install` trong thư mục VNCCad cũng được. Với Claude
Code: `claude mcp add vnccad -- "C:\VNCCad\vnccad-cli.exe" mcp --auto`.

## Mỗi lần làm việc

1. Trong VNCCad bấm **Cho Claude điều khiển VNCCad**. Nút bong bóng ở thanh trạng thái sáng lên.
2. Nhắn cho Claude, ví dụ:
   - "Vẽ trắc dọc từ bảng cọc này, tỷ lệ ngang 1/1000, đứng 1/100: …" (dán bảng từ Excel)
   - "Vẽ trắc ngang các cọc sau kèm bảng khối lượng đào đắp: …"
   - "Vẽ mặt bằng bố trí chung cầu 3 nhịp 33 m, mố chữ U, trụ thân hẹp, khổ A3 tỷ lệ 1/500"
   - "Kiểm tra bản vẽ đang mở: layer nào sai quy định TCVN, chữ nào thiếu dấu"
3. Claude vẽ thẳng vào bản vẽ đang mở. Mọi thay đổi hoàn tác được bằng Undo.
4. Xong việc bấm **Ngừng cho Claude điều khiển** (đóng VNCCad cũng tự ngừng).

Khi chưa bật, Claude vẫn vẽ được nhưng trên một bản vẽ ẩn, rồi lưu ra tệp.

## An toàn

- Cổng điều khiển chỉ mở trên máy này (127.0.0.1) và mỗi lần bật có một mã phiên mới. Chương
  trình khác hoặc trang web không biết mã phiên thì không gửi được lệnh.
- Mã phiên nằm trong tệp `claude-link.json` ở thư mục dữ liệu VNCCad của người dùng và bị xóa
  khi ngừng chia sẻ.
- Bản web của VNCCad không mở cổng nào.
