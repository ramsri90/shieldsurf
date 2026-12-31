#![cfg(unix)]

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::os::raw::c_char;
use std::os::unix::net::UnixStream;
use std::sync::OnceLock;
use std::time::Duration;

#[repr(C)]
pub struct WebKitWebExtension {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitWebPage {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitURIRequest {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitURIResponse {
    _private: [u8; 0],
}

#[repr(C)]
pub struct SoupMessageHeaders {
    _private: [u8; 0],
}

extern "C" {
    fn webkit_web_page_get_id(web_page: *mut WebKitWebPage) -> u64;
    fn webkit_web_page_get_uri(web_page: *mut WebKitWebPage) -> *const c_char;
    fn webkit_uri_request_get_uri(request: *mut WebKitURIRequest) -> *const c_char;
    fn webkit_uri_request_set_uri(request: *mut WebKitURIRequest, uri: *const c_char);
    fn webkit_uri_request_get_http_headers(
        request: *mut WebKitURIRequest,
    ) -> *mut SoupMessageHeaders;

    fn soup_message_headers_get_one(
        hdrs: *mut SoupMessageHeaders,
        name: *const c_char,
    ) -> *const c_char;
    fn soup_message_headers_replace(
        hdrs: *mut SoupMessageHeaders,
        name: *const c_char,
        value: *const c_char,
    );
}

static SOCKET_PATH: OnceLock<String> = OnceLock::new();

struct IpcConn {
    reader: BufReader<UnixStream>,
}

thread_local! {
    static IPC_CLIENT: RefCell<Option<IpcConn>> = const { RefCell::new(None) };
}

fn cstr_to_str<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().unwrap_or("")
}

fn infer_resource_type(uri: &str, accept: &str, x_requested_with: &str) -> &'static str {
    if x_requested_with.eq_ignore_ascii_case("XMLHttpRequest") {
        return "xmlhttprequest";
    }
    let path_part = uri.split(['?', '#']).next().unwrap_or(uri);
    let lower_path = path_part.to_ascii_lowercase();
    if lower_path.ends_with(".js") || lower_path.ends_with(".mjs") {
        return "script";
    }
    if lower_path.ends_with(".css") {
        return "stylesheet";
    }
    if lower_path.ends_with(".png")
        || lower_path.ends_with(".jpg")
        || lower_path.ends_with(".jpeg")
        || lower_path.ends_with(".gif")
        || lower_path.ends_with(".webp")
        || lower_path.ends_with(".svg")
        || lower_path.ends_with(".ico")
        || lower_path.ends_with(".avif")
    {
        return "image";
    }
    if lower_path.ends_with(".woff2")
        || lower_path.ends_with(".woff")
        || lower_path.ends_with(".ttf")
        || lower_path.ends_with(".otf")
    {
        return "font";
    }
    if lower_path.ends_with(".mp4")
        || lower_path.ends_with(".webm")
        || lower_path.ends_with(".m3u8")
        || lower_path.ends_with(".mp3")
    {
        return "media";
    }

    let accept_lower = accept.to_ascii_lowercase();
    if accept_lower.contains("text/css") {
        "stylesheet"
    } else if accept_lower.contains("image/") {
        "image"
    } else if accept_lower.contains("application/javascript")
        || accept_lower.contains("text/javascript")
    {
        "script"
    } else if accept_lower.contains("text/html") || accept_lower.contains("application/xhtml+xml")
    {
        "document"
    } else if accept_lower.contains("application/json") {
        "xmlhttprequest"
    } else if accept_lower.contains("font/") {
        "font"
    } else if accept_lower.contains("video/") || accept_lower.contains("audio/") {
        "media"
    } else {
        "other"
    }
}

fn sanitize_field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn query_main_process(
    page_id: u64,
    res_type: &str,
    source_uri: &str,
    request_uri: &str,
) -> Option<String> {
    let sock_path = SOCKET_PATH.get()?;
    let payload = format!(
        "{}\t{}\t{}\t{}\n",
        page_id,
        res_type,
        sanitize_field(source_uri),
        sanitize_field(request_uri)
    );

    IPC_CLIENT.with(|cell| {
        let mut slot = cell.borrow_mut();
        for _attempt in 0..2 {
            if slot.is_none() {
                if let Ok(stream) = UnixStream::connect(sock_path) {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(50)));
                    *slot = Some(IpcConn {
                        reader: BufReader::new(stream),
                    });
                } else {
                    return None;
                }
            }
            if let Some(conn) = slot.as_mut() {
                if conn.reader.get_mut().write_all(payload.as_bytes()).is_ok() {
                    let mut line = String::new();
                    if conn.reader.read_line(&mut line).is_ok() && !line.is_empty() {
                        return Some(line.trim_end_matches(['\r', '\n']).to_string());
                    }
                }
                // Reconnect once if pipe broke
                *slot = None;
            }
        }
        None
    })
}

fn inject_privacy_headers(headers: *mut SoupMessageHeaders) {
    if headers.is_null() {
        return;
    }
    unsafe {
        soup_message_headers_replace(headers, c"Sec-GPC".as_ptr(), c"1".as_ptr());
        soup_message_headers_replace(headers, c"DNT".as_ptr(), c"1".as_ptr());
    }
}

unsafe extern "C" fn on_send_request(
    page: *mut WebKitWebPage,
    request: *mut WebKitURIRequest,
    _redirected_response: *mut WebKitURIResponse,
    _user_data: glib_sys::gpointer,
) -> glib_sys::gboolean {
    let req_uri = cstr_to_str(webkit_uri_request_get_uri(request));
    if req_uri.is_empty()
        || req_uri.starts_with("data:")
        || req_uri.starts_with("blob:")
        || req_uri.starts_with("about:")
        || req_uri.starts_with("webkit:")
    {
        return glib_sys::GFALSE;
    }

    let page_id = webkit_web_page_get_id(page);
    let page_uri = cstr_to_str(webkit_web_page_get_uri(page));
    let headers = webkit_uri_request_get_http_headers(request);

    let accept = if !headers.is_null() {
        cstr_to_str(soup_message_headers_get_one(headers, c"Accept".as_ptr()))
    } else {
        ""
    };
    let x_req = if !headers.is_null() {
        cstr_to_str(soup_message_headers_get_one(
            headers,
            c"X-Requested-With".as_ptr(),
        ))
    } else {
        ""
    };

    let res_type = infer_resource_type(req_uri, accept, x_req);
    let source = if page_uri.is_empty() {
        req_uri
    } else {
        page_uri
    };

    match query_main_process(page_id, res_type, source, req_uri).as_deref() {
        Some("B") => glib_sys::GTRUE,
        Some("A1") => {
            inject_privacy_headers(headers);
            glib_sys::GFALSE
        }
        Some(resp) if resp.starts_with("R\t") => {
            let new_uri = &resp[2..];
            if let Ok(c_uri) = CString::new(new_uri) {
                webkit_uri_request_set_uri(request, c_uri.as_ptr());
            }
            inject_privacy_headers(headers);
            glib_sys::GFALSE
        }
        Some(resp) if resp.starts_with("R0\t") => {
            let new_uri = &resp[3..];
            if let Ok(c_uri) = CString::new(new_uri) {
                webkit_uri_request_set_uri(request, c_uri.as_ptr());
            }
            glib_sys::GFALSE
        }
        _ => glib_sys::GFALSE,
    }
}

unsafe extern "C" fn on_page_created(
    _extension: *mut WebKitWebExtension,
    page: *mut WebKitWebPage,
    _user_data: glib_sys::gpointer,
) {
    let cb: unsafe extern "C" fn(
        *mut WebKitWebPage,
        *mut WebKitURIRequest,
        *mut WebKitURIResponse,
        glib_sys::gpointer,
    ) -> glib_sys::gboolean = on_send_request;

    gobject_sys::g_signal_connect_data(
        page as *mut gobject_sys::GObject,
        c"send-request".as_ptr(),
        Some(std::mem::transmute::<
            unsafe extern "C" fn(
                *mut WebKitWebPage,
                *mut WebKitURIRequest,
                *mut WebKitURIResponse,
                glib_sys::gpointer,
            ) -> glib_sys::gboolean,
            unsafe extern "C" fn(),
        >(cb)),
        std::ptr::null_mut(),
        None,
        0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn webkit_web_extension_initialize_with_user_data(
    extension: *mut WebKitWebExtension,
    user_data: *const glib_sys::GVariant,
) {
    if !user_data.is_null() {
        let mut len: usize = 0;
        let ptr = glib_sys::g_variant_get_string(user_data as *mut glib_sys::GVariant, &mut len);
        if !ptr.is_null() {
            let slice = std::slice::from_raw_parts(ptr as *const u8, len);
            if let Ok(s) = std::str::from_utf8(slice) {
                let _ = SOCKET_PATH.set(s.to_string());
            }
        }
    }

    let cb: unsafe extern "C" fn(*mut WebKitWebExtension, *mut WebKitWebPage, glib_sys::gpointer) =
        on_page_created;

    gobject_sys::g_signal_connect_data(
        extension as *mut gobject_sys::GObject,
        c"page-created".as_ptr(),
        Some(std::mem::transmute::<
            unsafe extern "C" fn(
                *mut WebKitWebExtension,
                *mut WebKitWebPage,
                glib_sys::gpointer,
            ),
            unsafe extern "C" fn(),
        >(cb)),
        std::ptr::null_mut(),
        None,
        0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn webkit_web_extension_initialize(extension: *mut WebKitWebExtension) {
    webkit_web_extension_initialize_with_user_data(extension, std::ptr::null());
}
