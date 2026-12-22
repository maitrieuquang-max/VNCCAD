//! CADCraft in the browser.
//!
//! Runs the same [`cadcraft_ui_egui::CadApp`] as the desktop app through eframe's web runner
//! (wgpu: WebGPU where available, WebGL2 otherwise). Build with `trunk build --release` from this
//! directory (output in `dist/web`). URL flags: `?webgl` forces WebGL2, `?sample` opens the sample
//! drawing.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(target_arch = "wasm32")]
mod web {
    use std::{cell::RefCell, rc::Rc};

    use cadcraft_engine::Session;
    use cadcraft_ui_egui::{CadApp, Services};
    use wasm_bindgen::JsCast as _;
    use wasm_bindgen::prelude::Closure;

    /// Files picked in the browser, waiting to be opened on the next frame.
    type Inbox = Rc<RefCell<Vec<(String, Vec<u8>)>>>;

    const CANVAS_ID: &str = "cadcraft_canvas";
    const LOADING_ID: &str = "cadcraft_loading";

    /// VNCCad: a DWG being opened in steps, one per frame, so the page keeps painting (and the
    /// browser doesn't report it as hung): announce → convert to DXF → open.
    enum Staged {
        Announced(String, Vec<u8>),
        Converted(String, Vec<u8>),
    }

    struct Shell(CadApp, Inbox, Vec<Staged>, Option<cadcraft_ui_egui::selftest::SelfTest>);

    /// VNCCad: publish the self test's result for the CI browser check: the page title and a
    /// `<pre id="vnccad-selftest" data-result="ok|fail">` element.
    fn report_selftest(r: &Result<String, String>) {
        let (tag, text) = match r {
            Ok(t) => ("ok", format!("SELFTEST OK: {t}")),
            Err(t) => ("fail", format!("SELFTEST FAIL: {t}")),
        };
        log::info!("{text}");
        let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
        document.set_title(&text);
        if let (Ok(pre), Some(body)) = (document.create_element("pre"), document.body()) {
            pre.set_id("vnccad-selftest");
            let _ = pre.set_attribute("data-result", tag);
            pre.set_text_content(Some(&text));
            let _ = body.append_child(&pre);
        }
    }

    impl eframe::App for Shell {
        fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            // Dropped files: the browser reads them asynchronously into the inbox.
            for f in ctx.input(|i| i.raw.dropped_files.clone()) {
                let name = f.path().file_name().map_or_else(|| "Drawing.dxf".to_string(), |n| n.to_string_lossy().to_string());
                let (inbox, ctx) = (self.1.clone(), ctx.clone());
                wasm_bindgen_futures::spawn_local(async move {
                    match f.bytes_async().await {
                        Ok(bytes) => {
                            inbox.borrow_mut().push((name, bytes));
                            ctx.request_repaint();
                        }
                        Err(e) => log::error!("reading {name} failed: {e}"),
                    }
                });
            }
            let mut picked: Vec<(String, Vec<u8>)> = self.1.borrow_mut().drain(..).collect();
            // World files and fonts before the images and drawings that use them.
            picked.sort_by_key(|(n, _)| {
                let n = n.to_ascii_lowercase();
                if cadcraft_io::raster::is_image_name(&n) {
                    2
                } else if n.ends_with(".dxf") || n.ends_with(".dwg") {
                    3
                } else {
                    1
                }
            });
            // One heavy step per frame (files picked this frame wait for the next, so the
            // "opening…" message gets painted first).
            if !self.2.is_empty() {
                let step = self.2.remove(0);
                match step {
                    Staged::Announced(name, bytes) => match cadcraft_io::dwg_to_dxf(&bytes) {
                        Ok(dxf) => {
                            self.0.set_status(format!("Đang dựng bản vẽ {name}…"));
                            self.2.push(Staged::Converted(name, dxf));
                        }
                        Err(e) => {
                            self.0.session.echo(format!("Không mở được {name}: {e}"));
                            self.0.set_status(format!("Không mở được {name}"));
                        }
                    },
                    // DXF bytes under the DWG's name: the title (and Save) keep the .dwg name.
                    Staged::Converted(name, dxf) => {
                        self.0.open_bytes(&name, &dxf);
                        self.0.set_status(format!("Đã mở {name}"));
                    }
                }
                ctx.request_repaint();
            }
            for (name, bytes) in picked {
                if cadcraft_io::is_dwg(&bytes) {
                    self.0.set_status(format!("Đang mở {name}… (file DWG lớn có thể mất vài giây)"));
                    self.0.session.echo(format!("Đang mở {name}…"));
                    self.2.push(Staged::Announced(name, bytes));
                    ctx.request_repaint();
                } else {
                    self.0.open_bytes(&name, &bytes);
                }
            }
            self.0.logic(ctx);
            if let Some(t) = self.3.as_mut() {
                ctx.request_repaint();
                if let Some(r) = t.step(&mut self.0, js_sys::Date::now()) {
                    report_selftest(&r);
                    self.3 = None;
                }
            }
        }
        fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
            self.0.intercept_keys(ctx, raw);
        }
        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            self.0.ui(ui);
        }
    }

    /// VNCCad: a CJK font installed on this computer, through the browser's Local Font Access
    /// (Chrome/Edge ask the user first). The font lands in `inbox` as `cjk-local.ttc`.
    fn local_cjk_font(inbox: &Inbox, ctx: &egui::Context) {
        use wasm_bindgen::JsValue;
        const WANTED: [&str; 10] = [
            "SimSun",
            "MicrosoftYaHei",
            "SimHei",
            "NSimSun",
            "DengXian-Regular",
            "MS-Gothic",
            "MalgunGothic",
            "PingFangSC-Regular",
            "NotoSansCJKsc-Regular",
            "NotoSansSC-Regular",
        ];
        let (inbox, ctx) = (inbox.clone(), ctx.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let Some(window) = web_sys::window() else { return };
            // `?cjkcdn` (self test): skip the computer's fonts, test the download.
            if query().contains("cjkcdn") {
                cdn_cjk_font(&inbox, &ctx, true).await;
                return;
            }
            let Ok(f) = js_sys::Reflect::get(&window, &JsValue::from_str("queryLocalFonts")) else { return };
            let Some(f) = f.dyn_ref::<js_sys::Function>() else {
                log::warn!("queryLocalFonts is not available in this browser");
                cdn_cjk_font(&inbox, &ctx, true).await;
                return;
            };
            let Ok(p) = f.call0(&window) else { return };
            let Ok(p) = p.dyn_into::<js_sys::Promise>() else { return };
            let Ok(list) = wasm_bindgen_futures::JsFuture::from(p).await else {
                log::warn!("local font access was refused");
                cdn_cjk_font(&inbox, &ctx, true).await;
                return;
            };
            let list = js_sys::Array::from(&list);
            let name_of =
                |v: &JsValue| js_sys::Reflect::get(v, &JsValue::from_str("postscriptName")).ok().and_then(|n| n.as_string()).unwrap_or_default();
            let mut chosen: Option<JsValue> = None;
            for want in WANTED {
                if let Some(v) = list.iter().find(|v| name_of(v).eq_ignore_ascii_case(want)) {
                    chosen = Some(v);
                    break;
                }
            }
            let Some(font) = chosen else {
                log::warn!("no CJK font among the local fonts");
                cdn_cjk_font(&inbox, &ctx, true).await;
                return;
            };
            let Ok(blob_fn) = js_sys::Reflect::get(&font, &JsValue::from_str("blob")) else { return };
            let Some(blob_fn) = blob_fn.dyn_ref::<js_sys::Function>() else { return };
            let Ok(p) = blob_fn.call0(&font).and_then(|p| p.dyn_into::<js_sys::Promise>()) else { return };
            let Ok(blob) = wasm_bindgen_futures::JsFuture::from(p).await else { return };
            let Ok(blob) = blob.dyn_into::<web_sys::Blob>() else { return };
            let Ok(buf) = wasm_bindgen_futures::JsFuture::from(blob.array_buffer()).await else { return };
            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
            inbox.borrow_mut().push(("cjk-local.ttc".into(), bytes));
            ctx.request_repaint();
        });
    }

    /// VNCCad: open-licensed CJK fonts (SIL OFL) on public CDNs, tried in order. The first
    /// covers Chinese (simplified and traditional), Japanese kana and Korean Hangul.
    const CJK_FONT_URLS: [&str; 4] = [
        "https://cdn.jsdelivr.net/npm/@chanmeng666/archlang-font-cjk@1.0.0/ArchLangCJKSans-Regular.otf",
        "https://unpkg.com/@chanmeng666/archlang-font-cjk@1.0.0/ArchLangCJKSans-Regular.otf",
        "https://cdn.jsdelivr.net/npm/@embedpdf/fonts-sc@1.0.0/fonts/NotoSansHans-Regular.otf",
        "https://unpkg.com/@embedpdf/fonts-sc@1.0.0/fonts/NotoSansHans-Regular.otf",
    ];

    /// VNCCad: the CJK font from the browser's cache (`network` false: no download, used at
    /// start-up so a font fetched once keeps working offline) or downloaded from a CDN and
    /// cached. The font lands in `inbox` as `cjk-local.otf`.
    async fn cdn_cjk_font(inbox: &Inbox, ctx: &egui::Context, network: bool) {
        use wasm_bindgen::JsValue;
        const BODY: &str = "return (async () => {
            const tryCache = typeof caches !== 'undefined';
            const c = tryCache ? await caches.open('vnccad-fonts').catch(() => null) : null;
            for (const u of urls) {
                let r = c ? await c.match(u).catch(() => undefined) : undefined;
                if (!r && network) {
                    try {
                        r = await fetch(u, { mode: 'cors' });
                        if (!r.ok) { r = undefined; continue; }
                        if (c) { await c.put(u, r.clone()).catch(() => {}); }
                    } catch (e) { r = undefined; }
                }
                if (r) { return new Uint8Array(await r.arrayBuffer()); }
            }
            return null;
        })();";
        let f = js_sys::Function::new_with_args("urls, network", BODY);
        let urls = js_sys::Array::new();
        for u in CJK_FONT_URLS {
            urls.push(&JsValue::from_str(u));
        }
        let Ok(p) = f.call2(&JsValue::NULL, &urls, &JsValue::from_bool(network)) else { return };
        let Ok(p) = p.dyn_into::<js_sys::Promise>() else { return };
        match wasm_bindgen_futures::JsFuture::from(p).await {
            Ok(v) if !v.is_null() && !v.is_undefined() => {
                let bytes = js_sys::Uint8Array::new(&v).to_vec();
                if bytes.len() > 1000 {
                    inbox.borrow_mut().push(("cjk-local.otf".into(), bytes));
                    ctx.request_repaint();
                }
            }
            Ok(_) if network => log::warn!("could not download a CJK font (offline?)"),
            _ => {}
        }
    }

    /// VNCCad: print a PDF through the browser's print dialog (the PDF in a hidden frame; a new
    /// tab when the browser does not allow printing frames).
    fn print_pdf(name: &str, bytes: &[u8]) -> Result<String, String> {
        use wasm_bindgen::JsValue;
        const BODY: &str = "const blob = new Blob([bytes], { type: 'application/pdf' });
            const url = URL.createObjectURL(blob);
            const f = document.createElement('iframe');
            f.style.cssText = 'position:fixed;right:0;bottom:0;width:1px;height:1px;border:0;opacity:0';
            f.src = url;
            f.onload = () => setTimeout(() => {
                try { f.contentWindow.focus(); f.contentWindow.print(); }
                catch (e) { window.open(url, '_blank'); }
            }, 400);
            document.body.appendChild(f);
            setTimeout(() => { f.remove(); URL.revokeObjectURL(url); }, 600000);
            return true;";
        let f = js_sys::Function::new_with_args("bytes", BODY);
        f.call1(&JsValue::NULL, &js_sys::Uint8Array::from(bytes)).map_err(|e| format!("{e:?}"))?;
        Ok(format!("Đã mở hộp thoại in của trình duyệt cho {name}: chọn máy in rồi bấm In."))
    }

    /// VNCCad: the browser's clock in local time (date fields).
    fn local_now() -> f64 {
        let d = js_sys::Date::new_0();
        d.get_time() - d.get_timezone_offset() * 60_000.0
    }

    /// VNCCad: show the browser's file picker; the chosen drawing lands in `inbox`.
    fn request_open(inbox: &Inbox, ctx: &egui::Context) {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
        let Some(input) = document.create_element("input").ok().and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
        input.set_type("file");
        input.set_accept(".dxf,.dwg,.shx,.lsp,.fas,.vlx,.dcl,.sld,.scr,.vnss,.txt,.csv,.dat,.xyz,.tsv,.ttf,.otf,.ttc,.ctb,.stb,.png,.jpg,.jpeg,.bmp,.tif,.tiff,.jgw,.pgw,.tfw,.wld,.pdf,.kml,.kmz");
        let (inbox, ctx, picker) = (inbox.clone(), ctx.clone(), input.clone());
        input.set_multiple(true);
        let on_change = Closure::once_into_js(move || {
            let Some(files) = picker.files() else { return };
            for i in 0..files.length().min(32) {
                let Some(file) = files.get(i) else { continue };
                let name = file.name();
                let (inbox, ctx) = (inbox.clone(), ctx.clone());
                wasm_bindgen_futures::spawn_local(async move {
                    match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                        Ok(buf) => {
                            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                            inbox.borrow_mut().push((name, bytes));
                            ctx.request_repaint();
                        }
                        Err(e) => log::error!("reading {name} failed: {e:?}"),
                    }
                });
            }
        });
        input.set_onchange(Some(on_change.unchecked_ref()));
        input.click();
    }

    /// VNCCad: save `bytes` through the browser as a download called `name`.
    fn download(name: &str, bytes: &[u8]) {
        let Some(window) = web_sys::window() else { return };
        let Some(document) = window.document() else { return };
        let parts = js_sys::Array::new();
        parts.push(&js_sys::Uint8Array::from(bytes));
        let opts = web_sys::BlobPropertyBag::new();
        let mime = if name.to_ascii_lowercase().ends_with(".pdf") { "application/pdf" } else { "application/octet-stream" };
        opts.set_type(mime);
        let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else { return };
        let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
        if let Some(a) = document.create_element("a").ok().and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok()) {
            a.set_href(&url);
            a.set_download(name);
            a.click();
        }
        // Release the blob once the browser has taken it.
        let revoke = Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 60_000);
    }

    /// VNCCad: autosaves in the browser's IndexedDB (database `vnccad`, store `autosave`: per key
    /// `{title, path, time, data}`), which takes drawings of hundreds of MB, where localStorage
    /// held about 5 MB. IndexedDB only answers later, so the store keeps a copy in memory: it is
    /// loaded once at start (`ready` says when) and every write goes to both. Autosaves an older
    /// version left in localStorage are offered too, then removed. Without IndexedDB (private
    /// windows of some browsers) the old localStorage store is used.
    fn autosave_store() -> Option<cadcraft_ui_egui::autosave::AutosaveStore> {
        use cadcraft_ui_egui::autosave::{AutosaveEntry, AutosaveStore, age_text};
        use serde_json::Value;
        use std::cell::RefCell;
        use std::collections::BTreeMap;
        use std::rc::Rc;
        use wasm_bindgen::JsValue;

        const DB: &str = "vnccad";
        const STORE: &str = "autosave";

        #[derive(Default)]
        struct Cache {
            ready: bool,
            /// key → (title, path, time ms, DXF bytes)
            items: BTreeMap<String, (String, Option<String>, f64, Vec<u8>)>,
            db: Option<web_sys::IdbDatabase>,
        }

        fn idb_put(db: &web_sys::IdbDatabase, key: &str, title: &str, path: Option<&str>, time: f64, data: &[u8]) -> Result<(), String> {
            let tx = db
                .transaction_with_str_and_mode(STORE, web_sys::IdbTransactionMode::Readwrite)
                .map_err(|_| "IndexedDB không mở được giao dịch".to_string())?;
            let st = tx.object_store(STORE).map_err(|_| "IndexedDB thiếu kho autosave".to_string())?;
            let obj = js_sys::Object::new();
            let set = |k: &str, v: &JsValue| js_sys::Reflect::set(&obj, &JsValue::from_str(k), v).map(|_| ());
            set("title", &JsValue::from_str(title)).map_err(|_| "IndexedDB".to_string())?;
            set("path", &path.map_or(JsValue::NULL, JsValue::from_str)).map_err(|_| "IndexedDB".to_string())?;
            set("time", &JsValue::from_f64(time)).map_err(|_| "IndexedDB".to_string())?;
            set("data", &js_sys::Uint8Array::from(data)).map_err(|_| "IndexedDB".to_string())?;
            st.put_with_key(&obj, &JsValue::from_str(key)).map(|_| ()).map_err(|_| "bộ nhớ trình duyệt đã đầy".to_string())
        }

        fn idb_delete(db: &web_sys::IdbDatabase, key: &str) {
            if let Ok(tx) = db.transaction_with_str_and_mode(STORE, web_sys::IdbTransactionMode::Readwrite)
                && let Ok(st) = tx.object_store(STORE)
            {
                let _ = st.delete(&JsValue::from_str(key));
            }
        }

        /// Autosaves of an older version, in localStorage.
        fn legacy(cache: &mut Cache) {
            let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else { return };
            let n = st.length().unwrap_or(0);
            let keys: Vec<String> = (0..n).filter_map(|i| st.key(i).ok().flatten()).collect();
            for k in keys {
                let Some(key) = k.strip_prefix("vnccad-asm:") else { continue };
                let Some(meta) = st.get_item(&k).ok().flatten().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
                let Some(text) = st.get_item(&format!("vnccad-as:{key}")).ok().flatten() else { continue };
                let data = match text.strip_prefix("b64:") {
                    Some(b) => cadcraft_engine::cmd::file::base64_decode(b).unwrap_or_default(),
                    None => text.into_bytes(),
                };
                let title = meta.get("title").and_then(Value::as_str).unwrap_or("Bản vẽ").to_string();
                let path = meta.get("path").and_then(Value::as_str).map(str::to_string);
                let time = meta.get("time").and_then(Value::as_f64).unwrap_or(0.0);
                cache.items.insert(format!("ls:{key}"), (title, path, time, data));
            }
        }

        let idb = web_sys::window()?.indexed_db().ok().flatten()?;
        let open = idb.open_with_u32(DB, 1).ok()?;
        let cache = Rc::new(RefCell::new(Cache::default()));
        // First open: make the store.
        let up = Closure::<dyn FnMut(web_sys::IdbVersionChangeEvent)>::new({
            let open = open.clone();
            move |_e: web_sys::IdbVersionChangeEvent| {
                if let Ok(r) = open.result()
                    && let Ok(db) = r.dyn_into::<web_sys::IdbDatabase>()
                    && !db.object_store_names().contains(STORE)
                {
                    let _ = db.create_object_store(STORE);
                }
            }
        });
        open.set_onupgradeneeded(Some(up.as_ref().unchecked_ref()));
        up.forget();
        // Opened: read every autosave into memory, then say ready.
        let ok = Closure::<dyn FnMut(web_sys::Event)>::new({
            let open = open.clone();
            let cache = cache.clone();
            move |_e: web_sys::Event| {
                let Ok(db) = open.result().and_then(|r| r.dyn_into::<web_sys::IdbDatabase>().map_err(JsValue::from)) else {
                    cache.borrow_mut().ready = true;
                    return;
                };
                cache.borrow_mut().db = Some(db.clone());
                let all = db.transaction_with_str(STORE).and_then(|tx| tx.object_store(STORE)).and_then(|st| Ok((st.get_all_keys()?, st.get_all()?)));
                let Ok((keys_req, vals_req)) = all else {
                    let mut c = cache.borrow_mut();
                    legacy(&mut c);
                    c.ready = true;
                    return;
                };
                // Both requests run in one transaction, in order: the values come after the keys.
                let vals = vals_req.clone();
                let done = Closure::<dyn FnMut(web_sys::Event)>::new({
                    let cache = cache.clone();
                    move |_e: web_sys::Event| {
                        let mut c = cache.borrow_mut();
                        let keys = keys_req.result().ok().map(|v: JsValue| js_sys::Array::from(&v)).unwrap_or_default();
                        let values = vals.result().ok().map(|v: JsValue| js_sys::Array::from(&v)).unwrap_or_default();
                        for (k, v) in keys.iter().zip(values.iter()) {
                            let Some(key) = k.as_string() else { continue };
                            let get = |f: &str| js_sys::Reflect::get(&v, &JsValue::from_str(f)).ok();
                            let title = get("title").and_then(|x| x.as_string()).unwrap_or_else(|| "Bản vẽ".into());
                            let path = get("path").and_then(|x| x.as_string());
                            let time = get("time").and_then(|x| x.as_f64()).unwrap_or(0.0);
                            let data = get("data").filter(|x| x.is_object()).map(|x| js_sys::Uint8Array::new(&x).to_vec()).unwrap_or_default();
                            c.items.insert(key, (title, path, time, data));
                        }
                        legacy(&mut c);
                        c.ready = true;
                    }
                });
                vals_req.set_onsuccess(Some(done.as_ref().unchecked_ref()));
                done.forget();
                // A failed read still lets the app start (without leftovers to recover).
                let failed = Closure::<dyn FnMut(web_sys::Event)>::new({
                    let cache = cache.clone();
                    move |_e: web_sys::Event| {
                        let mut c = cache.borrow_mut();
                        legacy(&mut c);
                        c.ready = true;
                    }
                });
                vals_req.set_onerror(Some(failed.as_ref().unchecked_ref()));
                failed.forget();
            }
        });
        open.set_onsuccess(Some(ok.as_ref().unchecked_ref()));
        ok.forget();
        let fail = Closure::<dyn FnMut(web_sys::Event)>::new({
            let cache = cache.clone();
            move |_e: web_sys::Event| {
                let mut c = cache.borrow_mut();
                legacy(&mut c);
                c.ready = true;
            }
        });
        open.set_onerror(Some(fail.as_ref().unchecked_ref()));
        fail.forget();

        let (c1, c2, c3, c4, c5) = (cache.clone(), cache.clone(), cache.clone(), cache.clone(), cache);
        Some(AutosaveStore {
            run_tag: format!("w{}", js_sys::Date::now() as u64),
            interval_s: 60.0,
            location: "bộ nhớ trình duyệt (IndexedDB)".into(),
            put: Box::new(move |key, title, path, dxf| {
                let mut c = c1.borrow_mut();
                let time = js_sys::Date::now();
                if let Some(db) = c.db.clone() {
                    idb_put(&db, key, title, path, time, dxf)?;
                }
                c.items.insert(key.to_string(), (title.to_string(), path.map(str::to_string), time, dxf.to_vec()));
                Ok(())
            }),
            list: Box::new(move || {
                let now = js_sys::Date::now();
                let c = c2.borrow();
                let mut out: Vec<(f64, AutosaveEntry)> = c
                    .items
                    .iter()
                    .map(|(k, (t, p, time, _))| {
                        (*time, AutosaveEntry { key: k.clone(), title: t.clone(), path: p.clone(), age: age_text(now - time) })
                    })
                    .collect();
                out.sort_by(|a, b| b.0.total_cmp(&a.0));
                out.into_iter().map(|(_, e)| e).collect()
            }),
            get: Box::new(move |key| c3.borrow().items.get(key).map(|x| x.3.clone())),
            remove: Box::new(move |key| {
                let mut c = c4.borrow_mut();
                c.items.remove(key);
                if let Some(k) = key.strip_prefix("ls:") {
                    if let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
                        let _ = st.remove_item(&format!("vnccad-as:{k}"));
                        let _ = st.remove_item(&format!("vnccad-asm:{k}"));
                    }
                } else if let Some(db) = c.db.clone() {
                    idb_delete(&db, key);
                }
            }),
            ready: Some(Box::new(move || c5.borrow().ready)),
        })
    }

    /// VNCCad: register the service worker so the app keeps working without a network.
    fn register_offline() {
        let Some(window) = web_sys::window() else { return };
        let proto = window.location().protocol().unwrap_or_default();
        if proto != "https:" && window.location().hostname().unwrap_or_default() != "localhost" {
            return;
        }
        let sw = window.navigator().service_worker();
        let _ = sw.register("./sw.js");
    }

    fn query() -> String {
        web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
    }

    /// VNCCad: escape text for `inner_html`.
    fn html_escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }

    /// VNCCad: a panic can't be caught on the web (WebAssembly aborts), so the page would just stop
    /// responding with no word to the user. Show what happened and how to get the drawing back
    /// (the autosave, at most a minute old, is offered again after a reload). Installed before
    /// eframe's own handler, which chains to it.
    fn install_crash_notice() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            show_crash_notice(&info.to_string());
            previous(info);
        }));
    }

    fn show_crash_notice(detail: &str) {
        const ID: &str = "vnccad-crash";
        let Some(window) = web_sys::window() else { return };
        let Some(document) = window.document() else { return };
        if document.get_element_by_id(ID).is_some() {
            return;
        }
        let (Ok(el), Some(body)) = (document.create_element("div"), document.body()) else { return };
        el.set_id(ID);
        let _ = el.set_attribute(
            "style",
            "position:fixed;inset:0;z-index:99999;display:flex;align-items:center;justify-content:center;\
             background:rgba(20,22,26,0.88);color:#f2f2f2;font:15px/1.5 system-ui,sans-serif",
        );
        let href = html_escape(&window.location().href().unwrap_or_default());
        let detail: String = detail.chars().take(600).collect();
        el.set_inner_html(&format!(
            "<div style=\"max-width:560px;padding:24px 28px;background:#2a2d33;border-radius:8px\">\
             <h2 style=\"margin:0 0 8px\">VNCCad gặp lỗi và đã dừng</h2>\
             <p>Bản vẽ có thay đổi được tự lưu mỗi phút. Tải lại trang, rồi chọn <b>Khôi phục</b> \
             trong hộp thoại Khôi phục bản vẽ để lấy lại.</p>\
             <p><a href=\"{href}\" style=\"display:inline-block;padding:6px 16px;background:#3d7bd9;color:#fff;\
             border-radius:4px;text-decoration:none\">Tải lại trang</a></p>\
             <details><summary>Chi tiết lỗi (gửi kèm khi báo lỗi)</summary>\
             <pre style=\"white-space:pre-wrap;font-size:12px\">{}</pre></details></div>",
            html_escape(&detail)
        ));
        let _ = body.append_child(&el);
    }

    pub fn start() {
        install_crash_notice();
        eframe::WebLogger::init(log::LevelFilter::Info).ok();
        register_offline();
        cadcraft_engine::cmd::file::set_io(cadcraft_engine::cmd::file::IoHooks {
            read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
            write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        wasm_bindgen_futures::spawn_local(async {
            let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
            let Some(canvas) = document.get_element_by_id(CANVAS_ID).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else {
                log::error!("missing <canvas id=\"{CANVAS_ID}\">");
                return;
            };
            let mut options = eframe::WebOptions::default();
            if query().contains("webgl")
                && let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup
            {
                create.instance_descriptor.backends = eframe::wgpu::Backends::GL;
            }
            let result = eframe::WebRunner::new()
                .start(
                    canvas,
                    options,
                    Box::new(move |cc| {
                        let inbox: Inbox = Rc::new(RefCell::new(Vec::new()));
                        let (ib, ctx) = (inbox.clone(), cc.egui_ctx.clone());
                        let (ib2, ctx2) = (inbox.clone(), cc.egui_ctx.clone());
                        // A CJK font fetched in an earlier session (from the browser cache only).
                        {
                            let (ib3, ctx3) = (inbox.clone(), cc.egui_ctx.clone());
                            wasm_bindgen_futures::spawn_local(async move { cdn_cjk_font(&ib3, &ctx3, false).await });
                        }
                        let services = Services {
                            request_open: Some(Box::new(move || request_open(&ib, &ctx))),
                            download: Some(Box::new(download)),
                            autosave: autosave_store(),
                            local_fonts: Some(Box::new(move || local_cjk_font(&ib2, &ctx2))),
                            print_pdf: Some(Box::new(print_pdf)),
                            prefs_get: Some(Box::new(|k| web_sys::window()?.local_storage().ok()??.get_item(&format!("vnccad-pref:{k}")).ok()?)),
                            prefs_set: Some(Box::new(|k, v| {
                                if let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
                                    let _ = st.set_item(&format!("vnccad-pref:{k}"), v);
                                }
                            })),
                            ..Services::default()
                        };
                        let mut session = Session::new();
                        session.clock = Some(local_now);
                        let mut app = CadApp::new(session, services);
                        if let Some(rs) = &cc.wgpu_render_state {
                            app.set_wgpu(rs);
                        }
                        if query().contains("sample") {
                            let _ = app.run("ui.sample", serde_json::json!({}));
                        }
                        // VNCCad: `?selftest` (CI): open generated DWG files as a user would.
                        let selftest = query().contains("selftest").then(|| {
                            inbox.borrow_mut().extend(cadcraft_ui_egui::selftest::SelfTest::files());
                            cadcraft_ui_egui::selftest::SelfTest::new(js_sys::Date::now(), query().contains("cjk"))
                        });
                        Ok(Box::new(Shell(app, inbox, Vec::new(), selftest)))
                    }),
                )
                .await;
            if let Some(el) = document.get_element_by_id(LOADING_ID) {
                match result {
                    Ok(()) => el.remove(),
                    Err(e) => {
                        el.set_inner_html(&format!("<p>CADCraft failed to start: {e:?}</p><p>A browser with WebGPU or WebGL2 is required.</p>"))
                    }
                }
            }
        });
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("cadcraft-web only runs in the browser: build it with `trunk build --release` in apps/cadcraft-web");
}
