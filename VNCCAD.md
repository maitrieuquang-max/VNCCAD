# VNCCad

VNCCad là bản phát triển riêng (fork) của [CADCraft](https://github.com/storytold/cadcraft), phần mềm vẽ kỹ thuật kiểu AutoCAD viết bằng Rust. Giấy phép MIT OR Apache-2.0, giữ nguyên thông tin bản quyền gốc trong `LICENSE-*`, `NOTICE` và `ATTRIBUTION.md`.

Mục tiêu: một phần mềm CAD dùng được cho kỹ sư Việt Nam, chạy được cả **online** (trình duyệt) và **offline** (bản desktop, hoặc bản web đã cài như ứng dụng).

## Giai đoạn 1 – đã làm

| Hạng mục | Nội dung | File chính |
|---|---|---|
| Chữ tiếng Việt trong bản vẽ | Font nét vẽ có đủ 134 nguyên âm có dấu (sắc, huyền, hỏi, ngã, nặng; ă â ê ô ơ ư; đ Đ) và ký hiệu – — × ÷ ² ³ · ≤ ≥. TEXT/MTEXT/DIM hiển thị đúng trên mọi nền tảng, không cần cài font. | `crates/fonts/src/stroke.rs` |
| Giao diện tiếng Việt | Nhúng font Be Vietnam Pro (SIL OFL 1.1). Dòng lệnh, bảng thuộc tính, tên layer gõ tiếng Việt hiển thị đầy đủ, kể cả trên web. | `crates/ui-egui/src/theme.rs`, `assets/fonts/` |
| Mở file trên web | Nút Open / Ctrl+O mở hộp chọn file của trình duyệt (DXF). Kéo-thả file DXF vào cửa sổ để mở. | `apps/cadcraft-web/src/main.rs` |
| Lưu file trên web | Save / Save As tải bản vẽ về máy dạng DXF. | `crates/ui-egui/src/menus.rs` |
| Xuất PDF | Print / EXPORTPDF: trên web tải PDF về; trên desktop hỏi nơi lưu file. | `crates/ui-egui/src/menus.rs` |
| Chạy offline trên web (PWA) | Service worker lưu ứng dụng vào bộ nhớ trình duyệt sau lần mở đầu tiên. Có manifest để "Cài đặt ứng dụng" từ Chrome/Edge. | `apps/cadcraft-web/sw.js`, `manifest.webmanifest` |
| Desktop | Hộp mở file nhận cả DWG; hộp lưu có DXF, DWG, PDF, SVG, PNG. | `apps/cadcraft/src/main.rs` |
| Build tự động | GitHub Actions build bản web, Windows x64 và Linux mỗi lần push. | `.github/workflows/vnccad.yml` |
| Tự lưu + khôi phục sau sự cố | Bản vẽ có thay đổi chưa lưu được tự ghi DXF dự phòng (desktop: 2 phút/lần, web: 1 phút/lần) và khi thoát. Lần mở sau hiện hộp thoại *Khôi phục bản vẽ*: Khôi phục tất cả / Xóa bản tự lưu / Để sau. Save xong thì bản dự phòng tự xóa. | `crates/ui-egui/src/autosave.rs`, `apps/cadcraft/src/autosave_store.rs` |

### Nơi lưu bản tự lưu

- Windows: `%LOCALAPPDATA%\VNCCad\autosave`
- macOS: `~/Library/Application Support/VNCCad/autosave`
- Linux: `~/.local/share/VNCCad/autosave`
- Web: bộ nhớ trình duyệt (localStorage, khoảng 5 MB mỗi trang). Bản vẽ quá lớn sẽ không tự lưu được; chương trình báo một lần trên dòng lệnh.
- Đổi thư mục bằng biến môi trường `VNCCAD_AUTOSAVE_DIR`.

## Giai đoạn 2 – bù các chức năng 2D còn thiếu so với AutoCAD

| Hạng mục | Lệnh / cách dùng | Ghi chú |
|---|---|---|
| Bản vẽ cũ TCVN3 (ABC) và VNI | Tự chuyển khi mở file; `VNCONVERT` (ép mã `tcvn3`, `tcvn3h`, `vni` cho đối tượng chọn) | Nhận font `.VnTime`, `.VnTimeH` (chữ hoa), `VNI-Times`…, kể cả đổi font giữa dòng trong MTEXT; kiểu chữ được đổi sang Times New Roman/Arial |
| Font SHX | Tự tìm cạnh bản vẽ, thư mục `fonts/` cạnh bản vẽ, `VNCCad/fonts`, `VNCCAD_FONTS`, thư mục Fonts của AutoCAD đã cài; kéo-thả file `.shx`; `SHXFONTS` | Đọc shapes 1.0/1.1, unifont, bigfont; ký tự font thiếu (chữ Việt có dấu) lấy từ font nét có sẵn |
| Ảnh nền | `IMAGEATTACH` (PNG, JPEG, BMP, TIFF), `IMAGE` (liệt kê, báo file thiếu); kéo-thả ảnh | Có world file (`.jgw/.pgw/.tfw/.wld`) thì đặt đúng tọa độ; lưu DXF đầy đủ IMAGEDEF |
| PDF nền | `PDFATTACH` (`page`, `scale` = đơn vị bản vẽ/inch); kéo-thả PDF | Lưu DXF dạng PDFUNDERLAY + PDFDEFINITION |
| Tham chiếu ngoài (Xref) | `XATTACH`, `XREF` (`list`, `reload`, `detach`, `bind`) | Tự nạp lại khi mở; layer/block phụ thuộc đặt tên `XREF\|TÊN` và không lưu vào file |
| Cầu đường | `VNLAYERS` (bộ layer đường/cầu theo TCVN 8-20:2002), `TRACDOC`, `TRACNGANG`, `BANGKL`, `TRACTUYEN` (trắc dọc, trắc ngang theo tuyến kẻ trên bình đồ), `DUONGDO` (đường đỏ thiết kế), `APMCN` (áp mặt cắt điển hình, khối lượng đào đắp), `DANTO` (dàn trắc dọc, trắc ngang vào khung tên), `XUATCOC` (bảng cọc ra Excel), xem mục riêng | Dán bảng số liệu từ Excel (tab, `;` hoặc `,`; số thập phân dấu phẩy; lý trình `Km1+250.5`) |
| Tỷ lệ chú thích | `CANNOSCALE 1:100`; kiểu chữ/kích thước bật Annotative | Trong Model vẽ theo CANNOSCALE; trong viewport theo tỷ lệ viewport |
| Bảng nét in CTB | `PLOTSTYLE monochrome`, `grayscale` hoặc `<file>.ctb`; kéo-thả `.ctb` | Áp màu, độ dày nét, độ đậm nhạt theo số màu khi PLOT/EXPORTPDF; file `.ctb` đặt cạnh bản vẽ hoặc trong `VNCCad/plotstyles` |
| In theo vùng chọn | `PLOTWINDOW` (`VUNGIN`, `PW`): chọn 2 góc khung tên → khổ giấy A4…A0 → lưu PDF; `PAGESETUP` trong Model | Dùng cho bản vẽ đặt nhiều tờ trong Model. Hướng giấy theo hình dạng vùng in; thiết lập in của Model (khổ, vùng in, bảng nét) lưu trong file như AutoCAD |

### Giai đoạn 3 – nhóm, UCS, AutoLISP

| Hạng mục | Lệnh / cách dùng | Ghi chú |
|---|---|---|
| Nhóm đối tượng | `GROUP` (`G`; tùy chọn Name/Description), `UNGROUP`, `GROUPEDIT`, `GROUPS`; `PICKSTYLE` / Ctrl+Shift+A bật-tắt chọn theo nhóm | Bấm một đối tượng chọn cả nhóm. Lưu DXF trong `ACAD_GROUP` như AutoCAD |
| Hệ tọa độ người dùng | `UCS` (gốc + điểm trục X, `Object`, `Z`, `Previous`, `World`, `Named` Save/Restore/Delete), `UCSMAN` | Tọa độ gõ `x,y`, `@dx,dy`, `@d<a` theo UCS; `*x,y` là tọa độ thế giới. Ortho, polar, lưới, snap, con trỏ, biểu tượng UCS và tọa độ thanh trạng thái theo UCS. Lưu `$UCSORG/$UCSXDIR` và bảng UCS |
| Xoay màn hình theo tuyến | `PLAN` (theo UCS hiện tại; `PLAN {"world":true}` về WCS) | Trục X của UCS nằm ngang màn hình — vẽ dọc tuyến đường, trục cầu xiên. Zoom, pan, chọn bằng cửa sổ đều theo màn hình đã xoay |
| AutoLISP | `APPLOAD` (`AP`) hoặc kéo-thả `.lsp`; gõ tên lệnh `C:` đã nạp; gõ `(biểu thức)` hoặc `!biến` ở dòng lệnh; biểu thức trả lời được cả lời nhắc của lệnh khác | Có `defun`, `setq`, `if/cond/while/repeat/foreach`, `lambda/mapcar/apply`, hàm số học, chuỗi, danh sách, `wcmatch`, `vl-string-*`, `vl-sort`…; `command` (kể cả `pause`), `getpoint/getreal/getint/getdist/getangle/getstring/getkword/initget`, `entsel`, `ssget` (kể cả `"X"` + lọc), `entget/entmod/entmake/entdel/entlast/entnext`, `getvar/setvar`, `tblsearch`, `trans`, `osnap`, `*error*`. Một lệnh LISP = một bước Undo |
| Sửa block | `BEDIT` (`BE`: chọn block hoặc gõ tên), `REFEDIT` (chọn block), `BSAVE`, `BCLOSE` (Yes/No) | Block mở trong thẻ riêng, dùng mọi lệnh vẽ/sửa; BSAVE cập nhật mọi block cùng tên trong bản vẽ gốc (một bước Undo ở bản vẽ gốc) |
| Script | `SCRIPT` hoặc kéo-thả `.scr` | Như AutoCAD: dấu cách/xuống dòng là Enter; dòng `(…)` chạy LISP |

Giới hạn LISP: đối tượng ActiveX ngoài phần đã liệt kê ở Giai đoạn 4–5 chưa có; `entmake` hỗ trợ LINE, CIRCLE, ARC, POINT, LWPOLYLINE, TEXT, MTEXT, INSERT. Lệnh LISP được chạy lại từ đầu sau mỗi lần nhập (phát lại các câu trả lời trước) — với chương trình hỏi hàng trăm lần có thể chậm.

### Giai đoạn 4 – in hàng loạt, Visual LISP, DCL

| Hạng mục | Lệnh / cách dùng | Ghi chú |
|---|---|---|
| In hàng loạt | `PUBLISH` (`INHANGLOAT`, `BATCHPLOT`): mọi layout, hoặc tự tìm khung tên (block chèn nhiều lần, lớn nhất) trong Model → một file PDF nhiều trang | Thứ tự trang trái→phải, trên→dưới; khổ mặc định A3 cho khung tên, chọn được khổ/bảng nét. `publish.sheets` xem trước danh sách tờ |
| Ảnh/PDF nền khi in | `PLOT`, `PLOTWINDOW`, `EXPORTPDF`, `PUBLISH` | Ảnh nhúng vào PDF (giữ trong suốt), nằm dưới nét vẽ, cắt theo viewport |
| Phiên bản DWG khi lưu | `DWGVERSION 2000/2004/2007/2010/2013/2018` hoặc `SAVEAS` với `version` | Mặc định AutoCAD 2007 (AC1021), mở được bằng AutoCAD 2007 trở lên. Đã kiểm tra lưu-mở lại đủ chữ Việt, chữ Trung và ô gộp của bảng ở mọi phiên bản |
| Xref lồng nhau | `XATTACH`, `XREF reload` | Theo xref bên trong xref tới 8 cấp, chặn vòng lặp; layer phụ thuộc giữ tên `A\|B\|LAYER` |
| Bảng nét in theo tên (STB) | `PLOTSTYLE <file>.stb`; kéo-thả `.stb`; layer có thuộc tính `plotStyle` | Đọc kiểu in gán cho layer trong DXF/DWG (ACAD_PLOTSTYLENAME) và ghi lại khi lưu |
| Kích thước annotative từ file | `CANNOSCALE` | Kích thước annotative đọc từ file được dựng lại theo tỷ lệ chú thích (không còn cố định theo block `*D`) |
| Chữ Trung/Nhật/Hàn trên web | `CJKFONT` | Chrome/Edge: lấy font CJK của máy (SimSun, Microsoft YaHei…) sau khi bạn cho phép. Không có font máy (hoặc trình duyệt khác): tải một lần font mã nguồn mở ArchLang CJK Sans (SIL OFL, ~11 MB, chữ Trung giản thể/phồn thể, kana Nhật, Hangul Hàn) từ CDN jsDelivr/unpkg, lưu trong bộ nhớ trình duyệt để lần sau và khi offline tự dùng. Khi mở bản vẽ có chữ CJK mà thiếu font, dòng lệnh sẽ nhắc |
| Visual LISP | `vlax-curve-*` (getStartParam/EndParam, getStartPoint/EndPoint, getDistAtParam, getParamAtDist, getPointAtDist/Param, getClosestPointTo, getFirstDeriv, getArea, isClosed…), `vla-get-*/vla-put-*`, `vlax-get-property/put-property`, `vlax-ename->vla-object`, `vlax-3d-point`, `vla-AddLine/AddCircle/AddText/AddLightWeightPolyline`, `vla-delete` | Dùng được cho line, arc, circle, polyline (tham số = chỉ số đỉnh như AutoCAD), spline/ellipse (theo xấp xỉ). Thường dùng để rải cọc, cắm cọc theo tuyến |
| Hộp thoại DCL | `load_dialog`, `new_dialog`, `set_tile/get_tile/get_attr`, `action_tile`, `mode_tile`, `start_list/add_list/end_list`, `start_dialog/done_dialog/term_dialog/unload_dialog`; nạp `.dcl` bằng kéo-thả hoặc mở file (bản desktop đọc được cả đường dẫn ghi trong `load_dialog`) | Hiện: dialog, row/column (boxed), edit_box, popup_list, list_box, toggle, radio_button, button, text, slider, ok_cancel… Tile có `action_tile` chạy ngay khi đổi giá trị, hộp thoại giữ nguyên tới `done_dialog`. Ô ảnh `image`/`image_button`: `start_image`, `fill_image`, `vector_image`, `slide_image` (đọc slide `.sld` — kéo-thả hoặc mở file; thư viện `.slb` chưa đọc), `dimx_tile/dimy_tile`; bấm `image_button` trả `$x $y` |

### Giai đoạn 5 – reactor, block động, kiểm thử trình duyệt

| Hạng mục | Lệnh / cách dùng | Ghi chú |
|---|---|---|
| Reactor AutoLISP | `vlr-command-reactor`, `vlr-lisp-reactor`, `vlr-editor-reactor`, `vlr-dwg-reactor`, `vlr-object-reactor`; `vlr-remove/add/added-p/remove-all/reactors/type/data/data-set/reactions/reaction-set/owners/owner-add/owner-remove/current-reaction-name` | Sự kiện: `:vlr-commandWillStart/Ended/Cancelled/Failed`, `:vlr-lispWillStart/Ended/Cancelled`, `:vlr-beginSave/saveComplete`, `:vlr-modified/erased` (đối tượng). Callback chạy sau lệnh, cùng bước Undo với lệnh, không được hỏi người dùng. Reactor không lưu vào file (`vlr-pers` được chấp nhận, không có tác dụng) |
| Block động | `DYNPROP` (`THUOCTINHDONG`): chọn block → đổi thuộc tính; bảng Properties có nhóm "Dynamic block" khi chọn một block động | Đọc từ file AutoCAD: tham số Linear với hành động Stretch / Move / Array, tham số Flip, tham số Visibility (trạng thái hiển thị). Đổi thuộc tính tạo block `*U` mới như AutoCAD. Đã đối chiếu với bản vẽ thật: dựng lại 8 block động (kéo giãn 1.825–6.000) có khung bao trùng khớp với hình AutoCAD đã lưu; riêng các bản lặp của hành động Array bị thiếu vì bộ đọc DWG làm mất danh sách đối tượng của hành động này |
| Kiểm thử bản web trong trình duyệt thật | Mở trang với `?selftest` (CI chạy tự động bằng Chromium) | Mở DWG có chữ Việt + Trung và DWG 60.000 đối tượng theo đúng đường người dùng mở file, chạy LISP, tải font CJK từ CDN; đo thời gian luồng chính bị chiếm để phát hiện treo trang. Kết quả trên Chromium của GitHub Actions: DWG 60.000 đối tượng mở trong 0,9 s, font CJK tải xong 1,7 s, luồng chính bị chiếm lâu nhất 1,7 s (không treo). Kết quả hiện ở mục Annotations của mỗi lần chạy |

### Giai đoạn 6 – lấp các lệnh 2D còn thiếu (mục tiêu 90% AutoCAD 2D)

| Hạng mục | Lệnh | Ghi chú |
|---|---|---|
| Kiểm tra, sửa bản vẽ | `AUDIT` (`KIEMTRA`), `RECOVER` (`PHUCHOI`, File > Drawing Utilities) | Sửa: layer/kiểu đường/kiểu chữ/kiểu kích thước không tồn tại, block tham chiếu tới block thiếu, block tự chứa chính nó, đối tượng tọa độ hỏng hoặc rỗng, thành viên nhóm và trường đã mất, layer hiện hành không tồn tại. RECOVER = mở file rồi AUDIT |
| Thứ tự vẽ | `DRAWORDER` (`DR`: Above/Under/Front/Back), `TEXTTOFRONT`, `HATCHTOBACK` | Above/Under theo đối tượng tham chiếu như AutoCAD |
| Che nền (Wipeout) | `WIPEOUT`, `TEXTMASK` (`NENCHU`) | Wipeout giờ che thật các đối tượng vẽ trước nó — trên màn hình, PDF, SVG, PNG. Khung theo `WIPEOUTFRAME` (0 ẩn, 1 hiện và in, 2 chỉ hiện) |
| Chọn | `SELECTSIMILAR` (`CHONGIONG`) | Cùng loại, cùng layer, cùng tên block / kiểu chữ / kiểu kích thước |
| Layer | `COPYTOLAYER`, `LAYMRG` (`GIOPLAYER`), `LAYDEL` (`XOALAYER`) | Gộp/xóa cả đối tượng trong block; không cho xóa layer 0, Defpoints, layer xref |
| Chữ | `SCALETEXT`, `JUSTIFYTEXT` (`CANHCHU`) | Đổi căn lề mà chữ đứng yên (TEXT và MTEXT) |
| Mảng liên kết | `ARRAYRECT`, `ARRAYPOLAR` (gõ lệnh: Associative = Yes), `ARRAYEDIT` (`SUAMANG`) | Mảng là một đối tượng; ARRAYEDIT đổi số hàng/cột/khoảng cách, số phần tử/góc/xoay; EXPLODE trả lại từng đối tượng. Lưu trong bản ghi riêng của VNCCad (AutoCAD thấy block thường) |
| Cắt hiển thị block/xref | `XCLIP` (`XC`): New (chữ nhật hoặc chọn polyline/đường tròn), Delete | Đọc và ghi SPATIAL_FILTER như AutoCAD (DXF và DWG): bản vẽ AutoCAD có xref bị cắt hiện đúng |
| Thuộc tính block | `ATTSYNC` | Thêm/bớt thuộc tính theo định nghĩa mới, giữ giá trị theo tên thẻ |
| Trường (Field) | `FIELD` (`TRUONG`), `UPDATEFIELD` | Diện tích, chu vi, chiều dài, bán kính của đối tượng (hệ số đổi đơn vị, số lẻ, chữ trước/sau — vd `S = 12.50 m²`), ngày, tên file, tên layout. Tự cập nhật sau mỗi lệnh (cùng bước Undo) |
| Kích thước gấp khúc | `DIMJOGGED` (`JOG`) | Cho cung bán kính lớn (đường cong tuyến). Lưu DXF/DWG dạng kích thước bán kính kèm block hình vẽ, VNCCad đọc lại đủ điểm gấp |
| Mặt tô 2D | `SOLID` (`SO`) | 3 hoặc 4 điểm như AutoCAD |
| In ra máy in | `PRINTER` (`INMAY`, File > Print to Printer…, Ctrl+Shift+P) | Desktop: gửi PDF tới máy in mặc định (Windows qua chương trình đọc PDF có lệnh In; macOS/Linux qua `lp`), không được thì mở PDF để in; web: hộp thoại in của trình duyệt |
| Viewport đa giác | `VPCLIP` (`CATVP`): chọn viewport → Object (polyline kín/đường tròn) hoặc Delete | Bản vẽ AutoCAD có viewport cắt theo đa giác giờ hiện đúng; lưu lại đúng cách AutoCAD (viewport trỏ tới LWPOLYLINE) |
| Chèn bản vẽ khác làm block | `BLOCKFROMFILE` (`CHENFILE`, Insert > Block from File…) | Như INSERT → Browse của AutoCAD: file DXF/DWG thành block (kèm layer, kiểu chữ, block lồng), rồi INSERT hỏi điểm chèn. Chạy cả trên web |
| Copy/Paste giữa hai bản vẽ | `COPYCLIP` / `PASTECLIP` | Giờ mang theo định nghĩa block (cả block lồng, block động), layer, kiểu đường, kiểu chữ, kiểu kích thước — trước đây dán block sang bản vẽ khác bị mất hình |
| Công thức trong bảng | Gõ `=B2*C2`, `=SUM(B2:B10)`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `ROUND(x; n)` vào ô | Ô hiện giá trị; file lưu cả giá trị (AutoCAD và trình xem khác thấy số) lẫn công thức (VNCCad đọc lại). Đọc được số kiểu `12,5` và `1.250,75` |
| Cắt kích thước | `DIMBREAK` (`CATKT`): Auto / Manual / Remove | Auto cắt đường kích thước và đường gióng nơi đối tượng khác cắt qua |
| Hatch biên tròn | Đọc DXF/DWG | Hatch có biên là cung/đường tròn trọn vòng (cột tròn tô đặc…) hiện đúng; trước đây bị mất và AUDIT coi là lỗi |
| Express Tools | `BURST` (`PHABLOCK`), `TXT2MTXT` (`GOPCHU`), `TCOUNT` (`DANHSO`) | BURST giữ giá trị thuộc tính thành chữ; TCOUNT đánh số cọc/mốc theo thứ tự X hoặc Y (ghi đè, thêm trước, thêm sau) |

### Giai đoạn 7 – dung sai hình học, multiline thật, vẽ tay

| Nhóm | Lệnh (bí danh) | Ghi chú |
|---|---|---|
| Dung sai hình học | `TOLERANCE` (`TOL`, `DUNGSAI`) | Khung GD&T: 14 ký hiệu (vị trí, độ phẳng, độ vuông góc…), Ø, (M)/(L)/(S)/(P), chuẩn A B C, nhiều dòng; cỡ chữ theo kiểu kích thước. Đọc/ghi thực thể TOLERANCE của AutoCAD (DXF/DWG) |
| Multiline | `MLINE` (`ML`), `MLSTYLE` (`KIEUMLINE`) | MLINE giờ là thực thể MLINE thật theo kiểu (nhiều đường, độ lệch, màu, kiểu đường từng đường, nắp đầu thẳng/cung, nét góc, tô nền); đọc/ghi MLINE và MLINESTYLE qua DXF/DWG; EXPLODE ra các đường |
| Sửa multiline | `MLEDIT` (`SUAMLINE`) | Giao chéo kín/hở/gộp, chữ T kín/hở/gộp, nối góc, thêm/xóa đỉnh, cắt một đường/cắt hết, nối lại; nét cắt lưu được vào file |
| Vẽ tay | `SKETCH` (`VETAY`) | Bấm hạ/nhấc bút, ghi theo chuột; kiểu Polyline/Spline/Line (SKPOLY), bước ghi |
| Sửa lỗi | Lưu WIPEOUT | Wipeout (kể cả do TEXTMASK tạo) trước đây bị mất khi lưu; nay ghi đúng và đọc đúng chiều biên như AutoCAD |

### Giai đoạn 8 – mở rộng AutoLISP/ActiveX, DesignCenter, bảng công cụ

| Nhóm | Nội dung | Ghi chú |
|---|---|---|
| Tệp văn bản trong LISP | `open`, `close`, `read-line`, `write-line`, `read-char`, `write-char`, `princ`/`prin1`/`print` ra tệp | Xuất/nhập tọa độ cọc, bảng khối lượng ra CSV. Desktop ghi tệp thật; web: tệp .txt/.csv kéo vào được đọc theo tên, tệp ghi ra được tải xuống khi `close` |
| Tệp, thư mục | `vl-file-delete/copy/rename/size/systime`, `vl-directory-files`, `vl-mkdir`, `vl-filename-base/extension/directory/mktemp`, `fnsplitl`, `findfile`, `getenv/setenv`, `getcfg/setcfg` | |
| Bảng, từ điển | `tblnext`, `tblobjname`, `namedobjdict`, `dictsearch`, `dictnext`, `entmakex`, `regapp`, `layoutlist`, `textbox` | Lớp, kiểu đường, kiểu chữ, kiểu kích thước, block; nhóm, kiểu MLINE, layout |
| Chuỗi, danh sách, số | `vl-string-position/translate/mismatch/elt`, `vl-sort-i`, `vl-member-if-not`, `vl-symbol-value`, `vl-catch-all-error-p/-message`, `boole`, `cvunit`, `snvalid`… | `=` so sánh được ký hiệu |
| Đồ họa tạm | `grdraw`, `grvecs`, `(redraw)` | Nét tạm hiện trên màn hình đến REDRAW/REGEN |
| ActiveX (vla) | `vla-Move/Copy/Rotate/ScaleEntity/Mirror/Offset/Explode/GetBoundingBox`, `vla-AddMText/AddArc/AddPoint/AddEllipse/InsertBlock/AddDimAligned/AddDimRotated`, `vlax-invoke(-method)`, `vlax-for`, tập hợp `Layers`… (`vla-Item`, `vla-Add`, `vla-get-Count`), thuộc tính lớp (Color, Lock, Freeze, LayerOn…), `:vlax-true/:vlax-false` | |
| DesignCenter | `ADCENTER` (`ADC`, Ctrl+2) | Xem khối, lớp, kiểu đường, kiểu chữ, kiểu kích thước, kiểu MLINE của mọi bản vẽ đang mở; Chèn/Thêm vào bản vẽ đang vẽ (mang theo lớp, kiểu cần thiết) |
| Bảng công cụ | `TOOLPALETTES` (`TP`) | Công cụ một chạm: hatch, lệnh, block (ghim từ DesignCenter); thêm/xóa/sắp xếp; nhớ giữa các lần mở |

### Giai đoạn 9 – grread, bộ bản vẽ (Sheet Set)

| Nhóm | Nội dung | Ghi chú |
|---|---|---|
| LISP kéo chuột | `grread` (theo dõi chuột: `(5 pt)`, bấm: `(3 pt)`, phím: `(2 mã)`) | Chạy được các vòng `(while (= 5 (car (grread t))) (redraw) (grdraw …))` vẽ dây cao su; nét tạm tự xóa khi lisp chạy lại |
| `getfiled` | Hỏi tên tệp ở dòng lệnh (Enter = tên mặc định) | |
| Bộ bản vẽ | `SHEETSET` (`SSM`, `BOBANVE`) – thẻ thứ 4 của bảng bên phải | Tạo bộ, thêm layout (của nhiều bản vẽ) làm tờ, sửa số tờ/tên tờ, sắp xếp, đánh số lại (tiền tố, số chữ số); mở tờ (chuyển bản vẽ và layout, desktop tự mở tệp); cập nhật khung tên (thuộc tính SO_TO, TEN_BAN_VE, TONG_SO_TO, DU_AN, MA_DU_AN…); chèn bảng danh mục bản vẽ; in cả bộ ra một PDF; lưu/mở tệp `.vnss` |

### Kiểm thử với bản vẽ thật (DWG 2004, 22.000 đối tượng, ~11.000 block)

Thử với một bản vẽ mặt bằng nhà xưởng do đơn vị Trung Quốc lập (TArch/天正, chữ Trung, font SHX bigfont). Các lỗi tìm ra và đã sửa:

| Lỗi | Sửa |
|---|---|
| Chữ Trung Quốc (và Nhật, Hàn) hiện ô vuông khi máy không có font gốc (sysz/syfs.shx, simhei.ttf) | Ký tự font thiếu lấy từ font hệ thống có chữ CJK (SimSun/Microsoft YaHei trên Windows, PingFang trên macOS, Noto CJK trên Linux); đọc được font dạng `.ttc` |
| Tên layout, layer chữ Trung hiện ô vuông trên giao diện | Thêm font CJK hệ thống làm font dự phòng của giao diện |
| File DXF lưu ra ghi chữ Unicode thô với mã trang ANSI_1252: AutoCAD đọc ra chữ lỗi (cả tiếng Việt) | Ghi `\U+XXXX` như AutoCAD làm khi lưu bản 2000; DWG vốn đã đúng |
| Mẫu hatch dày đặc sinh 8 triệu nét khi thu nhỏ, dựng hình 1,6 s | Đường mẫu cách nhau dưới nửa pixel vẽ thành mảng tô: còn 180 nghìn nét, 0,6 s; khi in vẫn giữ đủ nét |
| Chuột để yên trên vùng vẽ vẫn vẽ lại liên tục (CPU 100%+) | Chỉ vẽ lại khi có thao tác |
| Không in được một tờ trong Model (chỉ in toàn bộ) | Lệnh `PLOTWINDOW`, thiết lập in Model |
| Bảng nét in gán trong bản vẽ không có trên máy → lệnh in báo lỗi và dừng | In theo màu đối tượng, báo tên bảng thiếu (như AutoCAD) |
| Tỷ lệ chú thích, bảng nét in của Model không được lưu vào file | Lưu trong LAYOUT "Model" và XRECORD `VNCCAD_SETTINGS` |

Đã kiểm tra: mở 0,7 s; lưu DWG/DXF rồi mở lại đủ 21.975 đối tượng, 188 block, 127 layer; DXF qua kiểm tra ezdxf 0 lỗi; chọn tất cả – di chuyển – hoàn tác; in tờ 1 ra PDF A1 đơn sắc, khung tên đọc rõ. `cadcraft-cli perf FILE.dwg` đo thời gian trên bản vẽ thật.

### Giới hạn hiện tại

- Chế độ offline của bản web chỉ có hiệu lực khi trang được phục vụ qua **HTTPS** (hoặc `localhost`) và đã mở online ít nhất một lần. Bản vẽ rất lớn trên web chậm hơn desktop.
- Phần lõi CADCraft vẫn đang ở giai đoạn phát triển sớm (xem `ROADMAP.md`). Nên lưu file thường xuyên.
- Block động: lưu file từ VNCCad giữ thuộc tính động cho VNCCad (bản ghi riêng), nhưng AutoCAD mở lại sẽ thấy block thường (các đối tượng tham số/hành động của AutoCAD không được ghi lại). Các tham số khác (Point, Polar, XY, Rotation, Lookup, Alignment) chưa hỗ trợ. Hành động Array trong file DWG có thể mất danh sách đối tượng khi đọc (giới hạn của bộ đọc DWG).
- Multiline: chưa cắt/kéo dài được bằng TRIM/EXTEND (như AutoCAD, phải dùng MLEDIT); góc nắp khác 90° chưa vẽ nghiêng.
- LISP: `grread` chỉ báo phím theo cả dòng gõ (ký tự đầu), không theo từng phím; `startapp`, registry không dùng được.
- Bộ bản vẽ: khung tên chỉ cập nhật trên các bản vẽ đang mở; in cả bộ bỏ qua tờ của bản vẽ chưa mở.
- Reactor LISP không lưu cùng bản vẽ; chưa có `vlr-mouse-reactor`, `vlr-sysvar-reactor` (tạo được nhưng không phát sự kiện).

## Build

### Cách 1: GitHub Actions (khuyến nghị)

1. Đưa mã nguồn lên một repo GitHub của anh (nhánh `vnccad` hoặc `main`).
2. Vào tab **Actions** → **VNCCad build**. Mỗi lần push sẽ tự chạy, hoặc bấm **Run workflow**.
3. Khi chạy xong (khoảng 15–25 phút), tải ở mục **Artifacts**:
   - `vnccad-web`: trang web tĩnh, deploy được ngay.
   - `vnccad-windows-x64`: `VNCCad.exe` chạy trực tiếp, không cần cài.
   - `vnccad-linux-x86_64`.

### Cách 2: Build trên máy

Cần cài Rust: <https://rustup.rs>.

```sh
# Bản desktop
cargo run --release -p cadcraft -- --sample

# Bản web
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
cd apps/cadcraft-web
trunk build --release        # kết quả trong dist/web
trunk serve                  # chạy thử tại http://127.0.0.1:8771
```

## Bản phát hành cho kỹ sư test

Đẩy một tag `v…`, hoặc một commit lên `main` có dòng `[release v0.9.2-beta.1]` trong nội dung: CI build xong sẽ tạo một **Release** trên GitHub gồm gói Windows, Linux, web và bộ test (`packaging/testkit`: hướng dẫn HTML, phiếu test Excel, bản vẽ/lisp/CSV mẫu). Kịch bản test nằm trong `packaging/testkit/scenarios.json`; bản vẽ mẫu tạo lại bằng `cargo test -p cadcraft-engine --lib make_testkit_drawing -- --ignored`.

## Thay đổi ở v0.9.2-beta.3 (sau đợt test thứ hai)

- Bắt điểm/chọn nhạy hơn; rê lên đường tròn hiện tâm; pickbox cho TRIM/EXTEND/OFFSET/FILLET/BREAK/JOIN; HATCH kết thúc bằng Space/Esc vẫn giữ hatch.
- Lệnh tắt (REC, AR, LE, MO…), gõ thiếu tên tự hoàn thành, nhận cả khi Telex đang bật; gợi ý lệnh trong ALIASEDIT.
- Dynamic Input: RECTANG nhập Dài/Rộng, LINE nhập Khoảng cách/Góc, Tab chuyển ô; TK + menu Shift+chuột phải; Object Snap Tracking (F11).
- Sửa chữ tại chỗ (TEXT/MTEXT/MLEADER), gõ thẳng vào ô bảng; MLEADER chỉnh cỡ mũi tên/tỉ lệ, MLEADERSTYLE; tạo kiểu chữ/kích thước một lần bấm.
- Layout có sẵn hiện đúng nội dung; mở bản vẽ đúng vùng đã lưu; khung MView: bảng thông số, VPLOCK, VPSCALE, kích đúp vào khung chắc chắn; dựng layout lớn nhanh hơn ~40 lần.
- PURGE và OPTIONS có hộp thoại; diện tích Hatch/Pline trong Properties; nhóm Layers/Dimension/Utilities trên Tool Sets.
- Google Earth: GEOCRS (VN-2000 theo tỉnh, UTM), EXPORTKMZ/EXPORTKML, IMPORTKML.

## Thay đổi ở v0.9.2-beta.2 (sau đợt test đầu)

- Click, quét chọn: tác dụng ngay khi nhấn chuột (một lần là được), kéo-thả để quét khung; quét cắt (crossing) không còn kéo theo kích thước bên cạnh.
- LINE/PLINE: đoạn mới hiện ngay; pan trong khung MV hiện ngay.
- TK (bám điểm tạm) và FROM tại mọi lời nhắc chọn điểm (MOVE, COPY…); MATCHPROP chọn nguồn/đích; SCALE/ROTATE Reference; BREAK polyline (cả kín); XLINE Ang theo 2 điểm; STRETCH nhiều grip (Shift+click).
- Hatch: click trong vùng để chọn; hatch liên kết đi theo đường bao (lưu trong DXF); HATCH → Retain boundary; HATCHGENERATEBOUNDARY (HGB).
- Kích đúp sửa: TEXT, MTEXT (Nền che — background mask), MLEADER, thuộc tính block (cả định dạng chữ), bảng (gõ từng ô; TABLE tự mở), kích thước, hatch, khung nhìn (tỉ lệ, khóa).
- Hộp thoại: UNITS, STYLE, DIMSTYLE (tạo mới từ kiểu có sẵn), PLOT (thông số trước khi in), PAGESETUP (Page Setup Manager), XREF, ALIASEDIT + REINIT.
- Ctrl+C/X/V trên desktop; Ctrl+Shift+V dán thành block.
- HIDEOBJECTS, ISOLATEOBJECTS, UNISOLATEOBJECTS.
- Tệp .FAS/.VLX: nhận diện và báo rõ (LISP đã biên dịch mã hóa, cần tệp .lsp nguồn).

## Đợt sửa 1 sau lần test thứ hai (tương tác cơ bản)

- **Bắt điểm, chọn đối tượng nhạy hơn:** vùng nhận click rộng hơn (khoảng 7–8 px quanh con trỏ thay vì 4–5 px) cho chọn đối tượng, kích đúp và mọi lệnh chọn bằng click.
- **Bắt điểm đường tròn/cung:** rê chuột lên **đường tròn** (không cần vào tâm) là hiện dấu Center như AutoCAD; bộ bắt điểm mặc định nay gồm Endpoint, Midpoint, Center, Node, Quadrant, Intersection, Insertion, Perpendicular, Extension (đổi trong DSETTINGS/OSNAP; Nearest bật thêm nếu cần).
- **Pickbox khi chọn đối tượng:** TRIM, EXTEND, OFFSET, FILLET, CHAMFER, BREAK, JOIN… (lời nhắc "Select …") hiện ô vuông chọn, tô sáng đối tượng dưới con trỏ và tạm tắt bắt điểm để click trúng đúng đối tượng.
- **HATCH:** SPACE/Enter kết thúc và giữ hatch; ESC sau khi đã chọn vùng cũng **giữ** hatch (như AutoCAD); ESC khi chưa chọn vùng nào thì hủy.
- **Lệnh tắt:** thêm `AR` (ARRAY: hỏi Rectangular/PAth/POlar), `LE` (MLEADER), `MO` (PROPERTIES), `RA`; gõ chưa đủ tên lệnh rồi Enter/Space thì chạy lệnh đang được gợi ý (vd. `RECT` → RECTANG); gõ nhầm khi bộ gõ tiếng Việt Telex đang bật (`Ẽ` thay cho `EX`) vẫn nhận đúng lệnh.
- **Gợi ý lệnh (AutoComplete):** ưu tiên đúng phím tắt, tìm theo cả chữ đầu của phím tắt; ô "Lệnh" trong ALIASEDIT có danh sách gợi ý khi gõ vài chữ đầu.
- **Phím SPACE:** nhận cả khi bàn phím/trình duyệt chỉ gửi phím mà không gửi ký tự (bộ gõ IME, bản web); nút trên thanh công cụ không còn "bấm lại" khi nhấn Space/Enter trong lúc đang chạy lệnh (trước đây có thể làm lệnh khởi động lại và mất nét đang vẽ).
- **Vẽ xong mà không thấy nét:** dòng lệnh báo rõ lý do — layer hiện hành đang tắt/đóng băng, đối tượng đang bị ẩn (ISOLATE), hoặc nét nằm ngoài vùng nhìn (gõ `Z` `E`).

## Đợt sửa 2 – nhập động, bám điểm tạm, Object Snap Tracking

- **Dynamic Input (F12) có ô nhập:** ở lời nhắc chọn điểm có điểm gốc, cạnh con trỏ có hai ô — *Khoảng cách* / *Góc* (LINE, PLINE, MOVE, COPY…), riêng RECTANG là *Dài* / *Rộng*. Gõ số vào ô đang sáng, **Tab** để khóa và chuyển ô (đường kéo theo giá trị đã khóa), Enter/Space để xong. Ví dụ RECTANG: chọn góc 1 → `12` Tab `5` Enter = hình 12×5 theo phía con trỏ. Gõ một số rồi Enter (không Tab) vẫn là nhập khoảng cách trực tiếp như cũ.
- **Bám điểm tạm (TK) và FROM:** gõ `TK`/`FROM`, hoặc **Shift + chuột phải** (Ctrl + chuột phải) ở lời nhắc chọn điểm để mở menu bắt điểm: TK, From, Endpoint, Midpoint, Intersection, Center, Quadrant, Tangent, Perpendicular, Nearest, None… Các điểm bám TK hiện dấu `+` nối nét đứt, con trỏ chạy vuông góc từ điểm bám cuối; dùng được trong MOVE, COPY và mọi lệnh hỏi điểm.
- **Bắt điểm một lần:** gõ `END`, `MID`, `CEN`, `QUA`, `INT`, `PER`, `TAN`, `NEA`, `NOD`, `INS`, `NON` tại lời nhắc chọn điểm.
- **Object Snap Tracking (OTRACK, F11):** dừng con trỏ trên một điểm bắt (khoảng nửa giây) để "nhận" điểm (dấu `+` xanh; dừng lại lần nữa để bỏ). Khi con trỏ thẳng hàng ngang/dọc với điểm đã nhận sẽ hiện đường bám nét đứt và con trỏ bám theo; chỗ hai đường bám cắt nhau cũng bắt được. Gõ số khi đang hiện đường bám = khoảng cách tính từ điểm đã nhận dọc theo đường đó.

## Đợt sửa 3 – sửa chữ tại chỗ, bảng, kiểu chữ/kích thước/ghi chú dẫn

- **Sửa chữ ngay trên bản vẽ:** kích đúp TEXT, MTEXT, MLEADER (hoặc gõ `ED`/TEXTEDIT rồi chọn) → ô sửa hiện đúng chỗ dòng chữ. TEXT: Enter xong; MTEXT/MLEADER: Enter xuống dòng, Ctrl+Enter hoặc bấm ra ngoài để xong; Esc bỏ. Nút `…` mở bảng thuộc tính đầy đủ như trước.
- **Gõ thẳng vào bảng (TABLE):** kích đúp vào một ô để gõ; **Tab**/Shift+Tab sang ô kế, **Enter** xuống ô dưới, Esc thoát. Ô gộp được nhận đúng; công thức (`=SUM(B2:B5)`…) gõ như cũ.
- **MLEADER:** bấm vào chữ của ghi chú dẫn là chọn được (trước đây phải trúng đường dẫn nên kích đúp không ăn). Trong lệnh có `Options` → `Arrowhead size` (cỡ mũi tên), `sCale` (tỉ lệ chung). Bảng Properties có Contents, Text height, **Arrow size**, **Overall scale** (gõ 2 = phóng to gấp đôi mũi tên, chữ, đoạn gãy). Lệnh `MLEADERSTYLE` (`MLS`) mở hộp thoại tạo/sửa kiểu: cỡ mũi tên, chiều cao chữ, khe hở, đoạn gãy, kiểu chữ.
- **Tạo kiểu mới một lần bấm:** STYLE (`ST`) và DIMSTYLE (`D`) điền sẵn tên kiểu mới (`Style1`, `Kieu KT 1`… sửa được) — bấm "Tạo mới" là có ngay, kiểu mới thành hiện hành.

## Đợt sửa 4a – mở bản vẽ đúng chỗ, Layout hiện nội dung

- **Layout có sẵn hiện ngay nội dung:** layout đọc từ file mở đúng khung nhìn đã lưu trong AutoCAD (khung nhìn tổng id 1 của layout), không còn mở ra tờ giấy trắng ở gốc tọa độ trong khi khung tên nằm ở tọa độ xa (trường hợp hay gặp với bản vẽ hạ tầng tọa độ VN2000) — trước đây trông như layout không được đọc.
- **Mở bản vẽ đúng vùng đã lưu:** Model mở tại khung nhìn lúc lưu file (*ACTIVE) thay vì Zoom Extents — bản vẽ có vài đối tượng lạc ở gốc 0,0 hoặc ở hệ tọa độ khác không còn bị thu nhỏ thành chấm.

## Đợt sửa 4b – khung nhìn (MView) trong Layout, tốc độ

- **Vào khung nhìn để bố trí in:** kích đúp vào trong khung → làm việc trong khung (MODEL trên thanh trạng thái); kéo chuột giữa / lăn chuột để di chuyển, phóng to nội dung; kích đúp ra ngoài khung để về tờ giấy. Nhận kích đúp chắc chắn cả với bản vẽ nặng (trước đây hay trượt nên tưởng "không vào được").
- **Khung bị khóa (Display locked):** khi vào khung đang khóa, dòng lệnh báo rõ; mở khóa bằng `VPLOCK` (`KHOAVP`) → OFF, hoặc Properties → Display locked.
- **Bảng thông số khung nhìn trong Properties:** chọn đường viền khung, hoặc đang ở trong khung: Display locked, Standard scale (1:1 … 1:10000), Custom scale (gõ `1:750`), View center X/Y, Center X/Y, Width, Height, Clipped. Lệnh `VPSCALE` (`TILEVP`): gõ tỉ lệ cho khung đang làm việc.
- **Nhanh hơn nhiều với bản vẽ lớn:** dựng layout có 2 khung nhìn từ 11,7 s xuống 0,3 s; đo phạm vi bản vẽ (Zoom, chọn, mở file) từ 6 s xuống 0,08 s. Nguyên nhân: spline trong block được lấy mẫu quá dày khi đo phạm vi, và hatch hoa văn mịn (GRASS, AR-CONC) tỉ lệ nhỏ trong Paper tạo hàng triệu nét — nay giới hạn mức chi tiết như AutoCAD.

## Đợt sửa 5 – PURGE, OPTIONS, Properties, Tool Sets

- **PURGE (`PU`) có hộp thoại:** liệt kê theo nhóm (Block, Layer, Linetype, Text style, Dim style, Multileader style) các mục không dùng, có ô đánh dấu từng mục, Lọc theo tên, "Xóa mục đã chọn", "Xóa tất cả", tùy chọn "Xóa cả mục lồng nhau" (block chỉ được một block không dùng tham chiếu, rồi layer/kiểu của nó). Như AutoCAD: block được định nghĩa khác tham chiếu, layer dùng trong block, kiểu hiện hành, layer 0/Defpoints, mục của xref không bị xóa. `-PURGE` / gọi lệnh kèm tham số vẫn xóa hết như trước.
- **OPTIONS (`OP`):** hộp thoại Tùy chọn — Hiển thị (cỡ con trỏ, độ dày nét, thanh công cụ/trạng thái, thẻ bản vẽ, ViewCube, biểu tượng UCS, số dòng lịch sử), Mở & Lưu (chu kỳ tự lưu, phiên bản DWG khi lưu), Vẽ (ô bắt điểm, OTRACK, nhập động, góc cực, mở DSETTINGS), Chọn (PICKBOX, cỡ grip, PICKFIRST, PICKADD, QPMODE), Người dùng (ALIASEDIT, UNITS). OK/Áp dụng/Mặc định; được lưu lại cho lần mở sau.
- **Properties:** Hatch có **Area** (trừ đảo bên trong) và **Perimeter**; Polyline hở cũng có Area (tính như khép kín, giống AutoCAD).
- **Tool Sets (bảng công cụ bên trái):** thêm nhóm **Layers** (LA, đặt layer hiện hành theo đối tượng, Match, Previous, Off/On, Isolate/Unisolate, Freeze/Thaw, Lock/Unlock, chuyển sang layer hiện hành), mở rộng **Dimension** (Jogged, Dim Break, Adjust Space, dời chữ kích thước, Center Mark, DIMSTYLE, MLEADERSTYLE, STYLE) và nhóm **Utilities** (DI, AA, LI, Measure, PURGE, OPTIONS).

## Trắc dọc, trắc ngang theo tuyến kẻ trên bình đồ: `TRACTUYEN`

Lệnh `TRACTUYEN` (gõ tắt `CATTUYEN`, `TDTN`; menu Draw > Road > Profile & Sections from Plan) vẽ trắc dọc tự nhiên và trắc ngang tại từng cọc từ bình đồ cao độ, theo tim tuyến anh kẻ trên bình đồ.

1. Kẻ tim tuyến bằng `PLINE` (đoạn thẳng và cung tròn đều được; lý trình tăng từ đỉnh đầu). Line, cung, 3D polyline, spline cũng dùng được.
2. Gõ `TRACTUYEN`, chọn tim tuyến, chọn đường đồng mức và điểm cao độ (gõ `ALL` để lấy cả bản vẽ), nhập khoảng cách cọc chi tiết, bề rộng trắc ngang mỗi bên, rồi chỉ điểm đặt trắc dọc hoặc Enter để tự đặt dưới bản vẽ.

| Nguồn cao độ được nhận | Ghi chú |
|---|---|
| Đường đồng mức là polyline có Elevation khác 0, 3D polyline, line có Z | Polyline có cung được chia nhỏ; đoạn dài được chèn thêm điểm |
| Point, block có Z; block có thuộc tính cao độ (tag `Z`, `H`, `ELEV…`, `CAO…`, `CD`) | |
| Chữ số cao độ (TEXT/MTEXT như `12,35`, `+12.35`) | Mặc định chỉ dùng khi các đối tượng không có Z. Điểm cao độ lấy ở POINT/block gần chữ nhất (trong 3 lần chiều cao chữ), không có thì lấy ở chân chữ |

Kết quả (một lần Ctrl+Z bỏ hết):
- **Mặt địa hình (TIN)** tam giác Delaunay từ các điểm trên; cao độ trên tuyến lấy đúng theo các cạnh tam giác cắt qua, không nội suy lại.
- **Cọc:** Km, H1…H9 (100 m), cọc chi tiết theo khoảng cách nhập, TĐ/P/TC ở đầu, giữa, cuối mỗi đường cong tròn, cọc địa hình ở chỗ mặt đất đổi dốc (lệch quá 0,25 m so với dây cung). Cọc thường đánh số C1, C2… theo thứ tự.
- **Trên bình đồ:** vạch cọc (lớp `COC`), tên cọc (lớp `COC_TEN`; lý trình ghi ở trắc dọc), đường trắc ngang (lớp `TUYEN_TRAC_NGANG`).
- **Trắc dọc tự nhiên** (tỷ lệ ngang 1/1000, đứng 1/100), bảng số liệu: Tên cọc, Cao độ tự nhiên, Khoảng cách lẻ, Cự ly cộng dồn, Lý trình.
- **Trắc ngang** tại từng cọc (tỷ lệ 1/200, 4 cột), bảng Cao độ TN và Khoảng cách; điểm cách nhau dưới 3,5 mm trên giấy được bỏ bớt để chữ không chồng.

Tham số dùng qua Claude/MCP hoặc script: `interval`, `width` (hoặc `left`, `right`), `startChainage`, `reverse`, `hscale`, `vscale`, `xscale`, `planScale`, `columns`, `terrainTol`, `textElevations` (`auto`/`true`/`false`), `curveStakes`, `terrainStakes`, `marks`, `sectionLines`, `profile`, `sections`, `origin`, `sectionsOrigin`. Bản vẽ tính theo mét (tọa độ VN-2000 hoặc tọa độ giả định). Ở đỉnh đồi hoặc đáy trũng chỉ có đường đồng mức, mặt địa hình phẳng bằng cao độ đường đồng mức trong cùng; đo thêm điểm cao độ đỉnh để chính xác. Đường đỏ thiết kế thêm bằng lệnh `DUONGDO` (mục dưới).

## Đường đỏ thiết kế trên trắc dọc: `DUONGDO`

Lệnh `DUONGDO` (gõ tắt `KEDD`; menu Draw > Road > Profile Design Line) thêm đường đỏ vào trắc dọc đã vẽ bằng `TRACTUYEN` hoặc `TRACDOC`.

1. Dùng `PLINE` kẻ đường đỏ ngay trên hình trắc dọc, mỗi đỉnh là một điểm đổi dốc (như kẻ trên giấy). Lý trình và cao độ đỉnh lấy theo vị trí điểm bấm trên trắc dọc.
2. Gõ `DUONGDO`, chọn polyline vừa kẻ, nhập bán kính đường cong đứng lồi (mặc định 4000 m) và lõm (mặc định 1500 m); nhập 0 nếu không bố trí đường cong.

VNCCad vẽ lại trắc dọc tại chỗ (một lần Ctrl+Z trở về như cũ), polyline kẻ tay được xóa:
- **Đường đỏ** (lớp `TRAC_DOC_TK`) với đường cong đứng parabol: T = R·|i₂ − i₁| / 2, P = T² / 2R; trên mỗi đường cong ghi "Lồi/Lõm R = …", "T = …   P = …" (lớp `KICH_THUOC` và `CHU`).
- **Bảng số liệu** đủ hàng: Tên cọc, Cao độ thiết kế, Cao độ tự nhiên, Đắp(+)/Đào(−), Khoảng cách lẻ, Cự ly cộng dồn, Lý trình, Độ dốc dọc / Chiều dài.
- Cảnh báo khi hai đường cong đứng chồng lên nhau hoặc đường cong vượt ra ngoài đầu tuyến.

Muốn đỉnh có cao độ đúng số chẵn, nhập trực tiếp: `TRACTUYEN` và `TRACDOC` nhận tham số `pvi` = [[lý trình, cao độ, R]…] (qua Claude/MCP hoặc script), `DUONGDO` cũng nhận `pvi` thay cho polyline. Kẻ lại đường đỏ mới rồi chạy `DUONGDO` lần nữa để sửa. Mỗi trắc dọc được ghi nhớ trong một nhóm (GROUP) `VNCCAD_TD<n>` lưu cùng file DXF.

## Áp mặt cắt điển hình, khối lượng đào đắp: `APMCN`

Lệnh `APMCN` (gõ tắt `APTK`; menu Draw > Road > Cut & Fill from Typical Section) dùng sau `TRACTUYEN` và `DUONGDO`.

1. Gõ `APMCN`, chọn tim tuyến, chọn các đường đồng mức/điểm cao độ (Enter = cả bản vẽ).
2. Nhập mặt cắt điển hình: bề rộng mặt đường (mặc định 7 m), lề gia cố mỗi bên (0,5 m), lề đất (0,5 m), mái đắp 1:m (1,5), mái đào 1:m (1,0).

VNCCad lấy cao độ đường đỏ tại từng cọc, áp mặt cắt điển hình (dốc ngang, kết cấu áo đường như `MCNDH`), vẽ lại toàn bộ trắc ngang tại chỗ (một lần Ctrl+Z trở về như cũ):
- **Đường thiết kế** (lớp `TRAC_NGANG_TK`), đáy áo đường (`MEP_DUONG`), mái đắp tới chân mái, nền đào có rãnh dọc 1:1 rồi mái đào tới mặt đất.
- **Bảng dưới trắc ngang** 3 hàng: Cao độ thiết kế, Cao độ tự nhiên, Khoảng cách; tiêu đề ghi F đào, F đắp (m²) tính tới đáy áo đường.
- **Bảng khối lượng** đào đắp theo diện tích trung bình giữa hai cọc, đặt dưới các trắc ngang, có dòng tổng.

Khối lượng chưa trừ bóc hữu cơ, vét bùn, đánh cấp, chưa tính khuôn đường riêng và hệ số đầm nén; cọc mà mái taluy chưa chạm đất trong bề rộng trắc ngang được báo trong cảnh báo (tăng `width`). Tham số qua Claude/MCP hoặc script: `alignment` / `alignmentLayer`, `terrain` / `terrainLayers`, `profile`, `carriageway`, `shoulder`, `verge`, `fillSlope`, `cutSlope`, `crossfall`, `vergeSlope`, `layers`, `ditch` ({depth, bottom}), `width`, `xscale`, `columns`, `sectionsOrigin`.

## Dàn trắc dọc, trắc ngang vào khung tên: `DANTO`

Lệnh `DANTO` (gõ tắt `XEPTO`; menu Draw > Road > Profile & Sections on Sheets) dùng sau `TRACTUYEN` (và `DUONGDO`, `APMCN` nếu có). Gõ `DANTO`, chọn khổ giấy (mặc định A3), nhập tên dự án và hạng mục cho khung tên.

VNCCad tạo mỗi tờ một layout (tên `TD1-TD01`, `TD1-TN01`, `TD1-KL01`…) có khung và khung tên TCVN (`KHUNGTEN`, đơn vị thiết kế ghi Công ty Cổ phần Xây dựng Việt Nguyên), số tờ / tổng số tờ, tỷ lệ, tên bản vẽ theo lý trình:
- **Trắc dọc** tỷ lệ của trắc dọc (1:1000/1:100): cắt theo lý trình tại cọc, cọc ở chỗ cắt lặp lại ở đầu tờ sau; tờ nào cũng có cột tên hàng của bảng số liệu.
- **Trắc ngang** tỷ lệ 1:200: xếp theo thứ tự cọc, mỗi tờ bao nhiêu mặt cắt vừa thì xếp bấy nhiêu, không cắt đôi mặt cắt nào.
- **Bảng khối lượng** (của `APMCN`): ngắt giữa các dòng, tờ sau lặp lại tiêu đề và hàng đầu bảng.

Hình trong model không bị dịch chuyển: mỗi tờ nhìn vào model qua khung nhìn đã khóa tỷ lệ (lớp `KHUNG_NHIN`, không in), nên sửa trắc dọc hay chạy lại `APMCN` thì tờ cập nhật theo; chạy lại `DANTO` thì thay các tờ cũ. In tất cả ra một file PDF nhiều trang bằng `PUBLISH`. Bản vẽ quá cao so với khổ đã chọn thì VNCCad tự dùng khổ lớn hơn và báo lại. Tham số qua Claude/MCP hoặc script: `profile`, `size`, `parts` (`profile`, `sections`, `table`), `fields`, `prefix`.

## Bảng cọc ra Excel: `XUATCOC`

Lệnh `XUATCOC` (gõ tắt `BANGCOC`; menu Draw > Road > Stake Table to Excel...) xuất trắc dọc vẽ sau cùng ra file Excel (.xlsx): bản desktop hỏi chỗ lưu, bản web tải về.

- **Sheet "Bảng cọc":** STT, tên cọc, lý trình (Km… và số mét), khoảng cách lẻ, cự ly cộng dồn, tọa độ X, Y của cọc trên tim tuyến, cao độ tự nhiên, cao độ thiết kế, đắp(+)/đào(−); có thêm F đào, F đắp khi đã chạy `APMCN`.
- **Sheet "Khối lượng đào đắp":** bảng khối lượng của `APMCN`, số là số (cộng, lọc được trong Excel).

Tọa độ lấy theo tim tuyến ở lớp `TIM_TUYEN` (không có lớp đó thì lệnh hỏi chọn tim tuyến, Enter để bỏ qua tọa độ). Số đọc lại từ hình trắc dọc nên lý trình làm tròn tới cm. Tham số qua Claude/MCP hoặc script: `profile`, `alignment` / `alignmentLayer`, `path`.

## Hộp thoại nhập thông số cho lệnh sinh bản vẽ

Gõ `MCNDH` (mặt cắt ngang điển hình), `VNCAU` (bố trí chung cầu), `THEPDAM` (cốt thép dầm) hoặc `THEPBE` (cốt thép bệ cọc), hay chọn trong menu Draw, VNCCad mở hộp thoại: các ô thông số chia nhóm, bên phải là hình xem trước vẽ lại ngay khi sửa số. Bấm **Vẽ vào bản vẽ** để vẽ (một lần Ctrl+Z bỏ được), **Mặc định** để về số mặc định. Số thập phân gõ dấu phẩy hay dấu chấm đều được; số ngoài giới hạn được đưa về giới hạn và báo dưới hình. Không cần trợ lý AI. Gõ `-MCNDH` (có dấu trừ) hoặc gọi qua script, Claude/MCP thì chạy thẳng không mở hộp thoại.

## Giao diện tiếng Việt

VNCCad mở bằng giao diện tiếng Việt: menu, bộ công cụ bên trái, chú thích nút trên thanh công cụ và thanh trạng thái, bảng Lớp và Thuộc tính, dòng lệnh. Đổi sang tiếng Anh (hoặc ngược lại) ở menu **Cửa sổ > Giao diện tiếng Việt / English**; lựa chọn được nhớ cho lần sau. Tên lệnh (LINE, TRACTUYEN…), lệnh tắt, script và LISP giữ nguyên. Một số hộp thoại cũ (Quản lý lớp, Thiết lập vẽ, Tùy chọn…) vẫn còn chữ tiếng Anh. Trên macOS, thanh menu hệ thống đổi ngôn ngữ sau khi mở lại VNCCad.

## Tự lưu bản web, gom thông tin báo lỗi

- **Tự lưu bản web** nay ghi vào IndexedDB của trình duyệt (chứa được bản vẽ hàng trăm MB) thay cho localStorage chỉ khoảng 5 MB; bản vẽ lớn trên web cũng được tự lưu mỗi phút. Bản tự lưu của bản cũ (trong localStorage) vẫn được đề nghị khôi phục một lần.
- **Trợ giúp > Gom thông tin báo lỗi...** tạo một file `VNCCad-bao-loi.zip` gồm phiên bản, hệ điều hành, lịch sử dòng lệnh gần nhất và bản vẽ đang mở (DXF). Bản vẽ có thể là tài liệu nội bộ: chỉ gửi cho người phụ trách VNCCad.

## Google Earth: xuất KMZ/KML, nhập KML/KMZ, hệ tọa độ VN-2000

| Lệnh | Cách dùng |
|---|---|
| `GEOCRS` (`HETOADO`) | Đặt hệ tọa độ của bản vẽ, lưu trong file: `VN2000 Đà Nẵng` (tên tỉnh), `VN2000 107°45' 3`, `VN2000 105 6` (múi 6°), `UTM 48N`. Dòng lệnh báo tọa độ WGS-84 giữa bản vẽ để kiểm tra nhanh. Đơn vị bản vẽ (m hay mm) tự nhận theo độ lớn tọa độ. |
| `EXPORTKMZ` (`XUATKMZ`, File > Export to Google Earth) | Xuất cả bản vẽ hoặc đối tượng chọn ra `.kmz` (web: tải về; desktop: hộp lưu). Mỗi layer là một thư mục trong Google Earth, giữ màu; line/polyline/cung/tròn/spline/block/kích thước → đường; hatch → vùng tô bán trong suốt (có lỗ); TEXT/MTEXT → nhãn. Google Earth mở đúng vùng chính của bản vẽ. Bản vẽ chưa có hệ tọa độ thì lệnh hỏi trước. `EXPORTKML`: tệp .kml không nén. |
| `IMPORTKML` (`NHAPKML`, Insert > Google Earth KML / KMZ) hoặc kéo-thả `.kml/.kmz` | Đưa đường, vùng, điểm (kèm tên) vẽ trên Google Earth vào bản vẽ theo hệ tọa độ đã đặt; mỗi thư mục KML thành layer `KML-…`. |

Chuyển đổi: VN-2000 (múi 3° k0 = 0,9999 / múi 6° k0 = 0,9996, kinh tuyến trục theo tỉnh – TT 973/2001) → WGS-84 bằng 7 tham số của Bộ TN&MT (QĐ 05/2007, EPSG 6960). Đã đối chiếu với PROJ 9: lệch dưới 2 cm. Kinh tuyến trục theo tên tỉnh cũ (trước sáp nhập 2025); tỉnh không có trong danh sách thì gõ trực tiếp kinh tuyến.

## Bản web trên GitHub Pages

Mỗi lần push lên nhánh `main`, workflow tự build và cập nhật trang:
**https://maitrieuquang-max.github.io/VNCCAD/**

## Deploy bản web lên Vercel (tùy chọn)

1. Giải nén artifact `vnccad-web` (hoặc lấy thư mục `dist/web`).
2. Chạy `npx vercel deploy --prod` trong thư mục đó, hoặc kéo-thả thư mục vào vercel.com → Add New → Project.
3. File `vercel.json` đi kèm đã đặt đúng kiểu MIME cho `.wasm` và tắt cache cho `sw.js`/`index.html`, để bản cập nhật đến người dùng ngay.

Sau khi mở trang lần đầu, Chrome/Edge sẽ hiện nút **Cài đặt** trên thanh địa chỉ. Ứng dụng đã cài sẽ mở như phần mềm riêng và chạy được khi mất mạng.

## Lộ trình tiếp theo

- **Giai đoạn 2:** nền bản đồ vệ tinh, đường đồng mức (chuyển từ DXF Toolkit), giao diện tiếng Việt.
- **Tiếp theo:** các tham số block động còn lại (Point, Polar, XY, Rotation, Lookup), ghi block động theo định dạng AutoCAD, sheet set.
