//! Suporte estendido a Drag-and-Drop e área de transferência do SO.
//!
//! No Windows, o `IDropTarget` padrão do `winit` aceita apenas `CF_HDROP`. Editores como VS Code
//! e Zed frequentemente enviam `text/uri-list` (`file:///...`) ou texto de caminho. Este módulo
//! registra um `IDropTarget` próprio que aceita `CF_HDROP`, `text/uri-list`,
//! `UniformResourceLocatorW` e caminhos em `CF_UNICODETEXT`, além de fornecer o parser para
//! colagem via `Ctrl+V` (`arboard`).

use std::path::{Path, PathBuf};

/// Evento recebido do `IDropTarget` nativo do sistema operacional.
#[derive(Debug)]
#[cfg_attr(
    not(target_os = "windows"),
    expect(
        dead_code,
        reason = "variantes construídas apenas pelo IDropTarget no Windows"
    )
)]
pub enum OsDropEvent {
    Hover(eframe::egui::Pos2),
    Leave,
    Drop {
        pos: eframe::egui::Pos2,
        paths: Vec<PathBuf>,
    },
}

/// Receptor não bloqueante de eventos de drag-and-drop do SO.
pub struct OsDropReceiver {
    #[cfg(target_os = "windows")]
    rx: std::sync::mpsc::Receiver<OsDropEvent>,
}

impl OsDropReceiver {
    /// Registra o `IDropTarget` estendido na janela (apenas Windows).
    pub fn register(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            win_impl::register(cc).map(|rx| Self { rx })
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = cc;
            None
        }
    }

    /// Drena todos os eventos pendentes sem bloquear a UI.
    #[cfg_attr(
        not(target_os = "windows"),
        expect(
            clippy::unused_self,
            reason = "mantém assinatura uniforme com a implementação Windows"
        )
    )]
    pub fn drain(&self) -> Vec<OsDropEvent> {
        #[cfg(target_os = "windows")]
        {
            let mut out = Vec::new();
            while let Ok(ev) = self.rx.try_recv() {
                out.push(ev);
            }
            out
        }
        #[cfg(not(target_os = "windows"))]
        {
            Vec::new()
        }
    }
}

/// Extrai caminhos locais válidos a partir de `text/uri-list` ou texto de caminhos.
pub fn parse_uri_or_path_lines(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_matches('"');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let candidate = if let Some(rest) = line
            .strip_prefix("file:///")
            .or_else(|| line.strip_prefix("FILE:///"))
        {
            let decoded = percent_decode(rest);
            // Em POSIX o `file:///tmp/a` precisa manter a barra inicial; no Windows
            // `file:///C:/a` já começa com `C:/`.
            #[cfg(target_os = "windows")]
            let normalized = decoded.replace('/', "\\");
            #[cfg(not(target_os = "windows"))]
            let normalized = format!("/{decoded}");
            PathBuf::from(normalized)
        } else {
            PathBuf::from(line)
        };
        if !out.contains(&candidate) && is_existing_local(&candidate) {
            out.push(candidate);
        }
    }
    out
}

fn is_existing_local(path: &Path) -> bool {
    path.exists()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0_usize;
    while let Some(&b) = bytes.get(idx) {
        if b == b'%'
            && let (Some(&h1), Some(&h2)) = (bytes.get(idx + 1), bytes.get(idx + 2))
            && let (Some(d1), Some(d2)) = (hex_val(h1), hex_val(h2))
        {
            out.push((d1 << 4) | d2);
            idx += 3;
            continue;
        }
        out.push(b);
        idx += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    clippy::inline_always,
    clippy::ref_as_ptr,
    reason = "Implementa IDropTarget COM (#[implement]) para aceitar text/uri-list (VS Code/Zed) além de CF_HDROP"
)]
mod win_impl {
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, SyncSender};

    use eframe::egui;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{HWND, POINTL};
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{
        CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
        IDropTarget_Impl, RegisterDragDrop, RevokeDragDrop,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::core::{Ref, Result as WinResult, implement, w};

    use super::{OsDropEvent, parse_uri_or_path_lines};

    #[implement(IDropTarget)]
    struct DropTarget {
        ctx: egui::Context,
        tx: SyncSender<OsDropEvent>,
        cf_uri_list: u16,
        cf_url_w: u16,
    }

    impl DropTarget {
        fn to_viewport_pos(&self, pt: POINTL) -> egui::Pos2 {
            let ppp = self.ctx.pixels_per_point().max(0.5);
            let origin = self
                .ctx
                .input(|i| i.viewport().inner_rect)
                .map_or(egui::Pos2::ZERO, |r| r.min);
            egui::pos2(pt.x as f32 / ppp - origin.x, pt.y as f32 / ppp - origin.y)
        }

        fn has_supported(&self, data: &IDataObject) -> bool {
            has_format(data, CF_HDROP.0)
                || (self.cf_uri_list != 0 && has_format(data, self.cf_uri_list))
                || (self.cf_url_w != 0 && has_format(data, self.cf_url_w))
                || has_format(data, CF_UNICODETEXT.0)
        }

        fn extract_paths(&self, data: &IDataObject) -> Vec<PathBuf> {
            let hdrop = extract_hdrop(data);
            if !hdrop.is_empty() {
                return hdrop;
            }
            if self.cf_uri_list != 0
                && let Some(text) = extract_utf8(data, self.cf_uri_list)
            {
                let paths = parse_uri_or_path_lines(&text);
                if !paths.is_empty() {
                    return paths;
                }
            }
            if self.cf_url_w != 0
                && let Some(text) = extract_utf16(data, self.cf_url_w)
            {
                let paths = parse_uri_or_path_lines(&text);
                if !paths.is_empty() {
                    return paths;
                }
            }
            if let Some(text) = extract_utf16(data, CF_UNICODETEXT.0) {
                return parse_uri_or_path_lines(&text);
            }
            Vec::new()
        }
    }

    impl IDropTarget_Impl for DropTarget_Impl {
        fn DragEnter(
            &self,
            pdataobj: Ref<'_, IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            let ok = pdataobj.as_ref().is_some_and(|d| self.has_supported(d));
            if !pdweffect.is_null() {
                // SAFETY: `pdweffect` é ponteiro de saída válido fornecido pelo runtime OLE.
                unsafe {
                    *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
                }
            }
            if ok {
                let _ = self
                    .tx
                    .try_send(OsDropEvent::Hover(self.to_viewport_pos(*pt)));
                self.ctx.request_repaint();
            }
            Ok(())
        }

        fn DragOver(
            &self,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            if !pdweffect.is_null() {
                // SAFETY: `pdweffect` é ponteiro de saída válido fornecido pelo runtime OLE.
                unsafe {
                    *pdweffect = DROPEFFECT_COPY;
                }
            }
            let _ = self
                .tx
                .try_send(OsDropEvent::Hover(self.to_viewport_pos(*pt)));
            self.ctx.request_repaint();
            Ok(())
        }

        fn DragLeave(&self) -> WinResult<()> {
            let _ = self.tx.try_send(OsDropEvent::Leave);
            self.ctx.request_repaint();
            Ok(())
        }

        fn Drop(
            &self,
            pdataobj: Ref<'_, IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            let paths = pdataobj
                .as_ref()
                .map(|d| self.extract_paths(d))
                .unwrap_or_default();
            if !pdweffect.is_null() {
                // SAFETY: `pdweffect` é ponteiro de saída válido fornecido pelo runtime OLE.
                unsafe {
                    *pdweffect = if paths.is_empty() {
                        DROPEFFECT_NONE
                    } else {
                        DROPEFFECT_COPY
                    };
                }
            }
            let _ = self.tx.try_send(OsDropEvent::Leave);
            if !paths.is_empty() {
                let _ = self.tx.try_send(OsDropEvent::Drop {
                    pos: self.to_viewport_pos(*pt),
                    paths,
                });
            }
            self.ctx.request_repaint();
            Ok(())
        }
    }

    pub fn register(cc: &eframe::CreationContext<'_>) -> Option<Receiver<OsDropEvent>> {
        let handle = cc.window_handle().ok()?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return None;
        };
        let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
        let (tx, rx) = mpsc::sync_channel(64);
        // SAFETY: RegisterClipboardFormatW aceita ponteiros NUL-terminados estáticos.
        let cf_uri_list = unsafe { RegisterClipboardFormatW(w!("text/uri-list")) } as u16;
        // SAFETY: RegisterClipboardFormatW aceita ponteiros NUL-terminados estáticos.
        let cf_url_w = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16;

        let target: IDropTarget = DropTarget {
            ctx: cc.egui_ctx.clone(),
            tx,
            cf_uri_list,
            cf_url_w,
        }
        .into();

        // SAFETY: `hwnd` é o HWND válido da janela principal recém-criada; substituímos o
        // IDropTarget do winit pelo nosso que também aceita text/uri-list (VS Code/Zed).
        unsafe {
            let _ = RevokeDragDrop(hwnd);
            if RegisterDragDrop(hwnd, &target).is_err() {
                return None;
            }
        }
        Some(rx)
    }

    fn format_etc(cf: u16) -> FORMATETC {
        FORMATETC {
            cfFormat: cf,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    fn has_format(data: &IDataObject, cf: u16) -> bool {
        let fmt = format_etc(cf);
        // SAFETY: `fmt` é estrutura local válida na stack passada por referência imutável.
        unsafe { data.QueryGetData(&raw const fmt).is_ok() }
    }

    fn extract_hdrop(data: &IDataObject) -> Vec<PathBuf> {
        let fmt = format_etc(CF_HDROP.0);
        // SAFETY: `fmt` é válido; GetData retorna STGMEDIUM gerenciado por ReleaseStgMedium.
        let Ok(mut medium) = (unsafe { data.GetData(&raw const fmt) }) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        // SAFETY: medium.u.hGlobal contém HDROP válido quando tymed == TYMED_HGLOBAL.
        unsafe {
            let hdrop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0_u16; (len as usize) + 1];
                let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                if let Some(used) = buf.get(..copied as usize) {
                    let s = String::from_utf16_lossy(used);
                    out.push(PathBuf::from(s));
                }
            }
            windows::Win32::System::Ole::ReleaseStgMedium(&raw mut medium);
        }
        out
    }

    fn extract_utf8(data: &IDataObject, cf: u16) -> Option<String> {
        let fmt = format_etc(cf);
        // SAFETY: `fmt` é válido; GetData retorna STGMEDIUM liberado via ReleaseStgMedium.
        let mut medium = unsafe { data.GetData(&raw const fmt).ok()? };
        // SAFETY: hGlobal bloqueado temporariamente para leitura e liberado em seguida.
        unsafe {
            let hglobal = medium.u.hGlobal;
            let size = GlobalSize(hglobal);
            let ptr = GlobalLock(hglobal).cast::<u8>();
            let text = if !ptr.is_null() && size > 0 {
                let slice = std::slice::from_raw_parts(ptr, size);
                let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                slice
                    .get(..end)
                    .map(|used| String::from_utf8_lossy(used).into_owned())
            } else {
                None
            };
            let _ = GlobalUnlock(hglobal);
            windows::Win32::System::Ole::ReleaseStgMedium(&raw mut medium);
            text
        }
    }

    fn extract_utf16(data: &IDataObject, cf: u16) -> Option<String> {
        let fmt = format_etc(cf);
        // SAFETY: `fmt` é válido; GetData retorna STGMEDIUM liberado via ReleaseStgMedium.
        let mut medium = unsafe { data.GetData(&raw const fmt).ok()? };
        // SAFETY: hGlobal bloqueado temporariamente para leitura UTF-16 e liberado em seguida.
        unsafe {
            let hglobal = medium.u.hGlobal;
            let size = GlobalSize(hglobal);
            let ptr = GlobalLock(hglobal).cast::<u16>();
            let text = if !ptr.is_null() && size >= 2 {
                let slice = std::slice::from_raw_parts(ptr, size / 2);
                let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                slice.get(..end).map(String::from_utf16_lossy)
            } else {
                None
            };
            let _ = GlobalUnlock(hglobal);
            windows::Win32::System::Ole::ReleaseStgMedium(&raw mut medium);
            text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_uri_or_path_lines_decodes_and_filters() {
        let dir = std::env::temp_dir();
        let file = dir.join("filersk_uri_test_file.txt");
        std::fs::write(&file, b"ok").expect("cria arquivo");

        let raw_path = file.to_string_lossy().replace('\\', "/");
        let uri = if raw_path.starts_with('/') {
            format!("file://{raw_path}")
        } else {
            format!("file:///{raw_path}")
        };
        let payload = format!("# comment\n{uri}\n/nonexistent/path/xyz123\n");
        let parsed = parse_uri_or_path_lines(&payload);
        assert_eq!(parsed, vec![file.clone()]);

        let _ = std::fs::remove_file(file);
    }
}
