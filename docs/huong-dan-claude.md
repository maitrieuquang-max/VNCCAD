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
   - "Tạo khung tên A1 tỷ lệ 1/50, dự án Cầu Ngã Ba, tờ KC-01 trên 25"
3. Claude vẽ thẳng vào bản vẽ đang mở. Mọi thay đổi hoàn tác được bằng Undo.
4. Xong việc bấm **Ngừng cho Claude điều khiển** (đóng VNCCad cũng tự ngừng).

Khi chưa bật, Claude vẫn vẽ được nhưng trên một bản vẽ ẩn, rồi lưu ra tệp.

## An toàn

- Cổng điều khiển chỉ mở trên máy này (127.0.0.1) và mỗi lần bật có một mã phiên mới. Chương
  trình khác hoặc trang web không biết mã phiên thì không gửi được lệnh.
- Mã phiên nằm trong tệp `claude-link.json` ở thư mục dữ liệu VNCCad của người dùng và bị xóa
  khi ngừng chia sẻ.
- Bản web của VNCCad không mở cổng nào.

## Mẫu bản vẽ có sẵn

- `KHUNGTEN`: khung bản vẽ A0–A4 (ngang hoặc đứng) theo TCVN 7285:2003, lề trái 20 mm, các lề
  khác 10 mm, kèm khung tên rộng 180 mm. Các ô khung tên là thuộc tính (DU_AN, HANG_MUC,
  TEN_BAN_VE, SO_TO, TONG_SO_TO, TY_LE, NGAY, DON_VI, THIET_KE, KIEM_TRA, CHU_TRI, CHU_NHIEM,
  MA_DU_AN), nên Bộ bản vẽ (SHEETSET) tự điền số tờ và tên bản vẽ. Công ty có mẫu khung tên
  riêng thì định nghĩa lại block `VN_KHUNG_A3_NGANG`… và giữ nguyên tên thuộc tính.
- `VNSTYLES`: kiểu chữ `VN` (Arial) và kiểu kích thước `VN_1-100`, `VN_1-200`… cho từng tỷ lệ,
  chữ và mũi tên cao 2,5 mm trên giấy, dấu thập phân là dấu phẩy.
- Cả hai có ở thẻ "Khung tên" trong Tools > Road & Bridge Tools…

## Sinh bản vẽ theo tham số (đợt 4)

Mỗi lệnh dưới đây vẽ xong trong một bước hoàn tác (Ctrl+Z một lần là bỏ hết). Nếu tham số sai, lệnh báo lỗi và bản vẽ giữ nguyên. Claude gọi được tất cả qua MCP; trong máy chủ MCP có sẵn các mẫu lệnh `mat_cat_dien_hinh`, `bo_tri_chung_cau`, `cot_thep`.

| Lệnh | Bản vẽ | Đơn vị | Tham số chính |
|---|---|---|---|
| `MCNDH` | Mặt cắt ngang điển hình đường | m | carriageway, shoulder, verge, crossfall, height (âm là nền đào), fillSlope, cutSlope, ditch, layers, scale |
| `VNCAU` | Bố trí chung cầu, mặt chính | m | spans, deckLevel, depth, ground, water, pier, abutment, piles, startChainage, scale |
| `THEPDAM` | Cốt thép dầm chữ nhật và mặt cắt 1-1 | mm | b, h, length, cover, bottom, top, stirrup, scale |
| `THEPBE` | Cốt thép bệ cọc, móng: mặt bằng và mặt cắt | mm | a, b, h, cover, bottom, top, piles, scale |
| `BANGTHEP` | Bảng thống kê cốt thép | mm | bars hoặc data (Số hiệu; Ø; Chiều dài; Số thanh; Hình dạng) |

`TRACDOC` có thêm hàng "Độ dốc dọc (%) / Chiều dài (m)" tính từ cao độ thiết kế (tắt bằng `slopeBand: false`).

Khối lượng thép lấy 7850 kg/m³ × πd²/4 (Ø20 ≈ 2,466 kg/m). Chiều dài thanh là chiều dài theo tim thanh kể cả móc (10d, tối thiểu 100 mm), chưa trừ độ dãn khi uốn. Bản vẽ bố trí chung cầu là sơ đồ để bắt đầu; kích thước kết cấu lấy theo tính toán thiết kế.

## Trợ lý AI trong VNCCad (đợt 5)

Ngoài cách để Claude Desktop điều khiển VNCCad, nay có khung chat ngay trong VNCCad:
**Tools > Trợ lý AI (chat)...**, nút bong bóng chat trên thanh công cụ, hoặc gõ `AICHAT`.
Viết yêu cầu bằng tiếng Việt, AI gọi các lệnh VNCCad (kể cả các lệnh sinh bản vẽ ở đợt 4)
để vẽ vào bản vẽ đang mở.

### Chọn AI

| Dịch vụ | Mất phí? | Cần khóa | Ghi chú |
|---|---|---|---|
| Claude (Anthropic) | Trả theo lượng dùng | Có | Tốt nhất cho yêu cầu phức tạp |
| Google Gemini | Có hạn mức miễn phí | Có | Khóa lấy ở Google AI Studio |
| Groq | Có hạn mức miễn phí | Có | Nhanh, mô hình mã nguồn mở |
| OpenRouter | Có mô hình miễn phí | Có | Nhiều mô hình trong một khóa |
| Ollama | Miễn phí | Không | Chạy trên máy mình, dữ liệu không ra ngoài |
| LM Studio | Miễn phí | Không | Chạy trên máy mình, dữ liệu không ra ngoài |
| Máy chủ khác | Tùy | Tùy | Bất kỳ máy chủ nói chuẩn OpenAI, kể cả máy chủ AI nội bộ sau này |

Mở mục **Chọn AI và khóa**, chọn dịch vụ, bấm **Lấy danh sách** để chọn mô hình, dán khóa và
bấm **Lưu**. Dòng dưới mục này luôn nói câu hỏi và thông tin bản vẽ được gửi đi đâu.

Với Ollama: cài Ollama, chạy `ollama pull qwen3:8b` (hoặc mô hình khác hỗ trợ gọi công cụ),
rồi chọn Ollama trong khung chat. Máy yếu nên dùng mô hình nhỏ; VNCCad tự đưa cho mô hình nhỏ
ít công cụ hơn (chỉ các lệnh sinh bản vẽ và vài lệnh an toàn).

### Khóa API được giữ ở đâu

Khóa không bao giờ được ghi vào thư mục chương trình, tệp cài đặt hay bản vẽ:

- Windows: Windows Credential Manager (mục "VNCCad AI");
- macOS: Keychain;
- Linux: tệp `ai-keys.json` cạnh thư mục cài đặt người dùng, chỉ người dùng đọc được.

Biến môi trường được ưu tiên nếu có: `VNCCAD_AI_KEY_<DỊCH_VỤ>` (ví dụ `VNCCAD_AI_KEY_GEMINI`),
hoặc `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GROQ_API_KEY`, `OPENROUTER_API_KEY`. Nút **Xóa**
quên khóa đã lưu. Máy dùng proxy công ty thì VNCCad đi qua proxy trong `HTTPS_PROXY`; AI chạy
trên máy (localhost) luôn được gọi thẳng.

### AI được làm gì, không được làm gì

- Mặc định **Hỏi trước khi AI thay đổi bản vẽ** đang bật: mỗi bước vẽ hiện thẻ "AI muốn: ..."
  với nút **Vẽ** và **Bỏ qua**. Xem bản vẽ, phóng to, tra lệnh thì không cần hỏi.
- Sau mỗi câu hỏi, nút **Hoàn tác thay đổi của AI ở lượt này** gỡ hết những gì AI vừa vẽ.
- AI không được mở, lưu, xuất, in tệp, chạy LISP hay script, gắn tham chiếu ngoài, hay
  bấm vào giao diện. Các yêu cầu đó bị từ chối và AI được báo lại.
- Mỗi câu hỏi tối đa 12 lượt gọi lệnh; quá thì dừng để người dùng kiểm tra.
- Nút **Dừng** cắt ngang câu đang làm; câu trả lời đến muộn bị bỏ qua.
- Kết quả AI vẽ là bản nháp: kiểm tra lại số liệu trước khi dùng.
