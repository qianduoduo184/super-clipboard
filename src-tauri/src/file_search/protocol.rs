use super::FileSearchState;
use quick_xml::{
    events::{BytesStart, Event},
    Reader, Writer,
};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use tauri::http::{Request, Response};

pub fn media_response(state: &FileSearchState, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let method = request.method().as_str();
    if method == "OPTIONS" {
        return response(204, Vec::new(), "text/plain", None, None);
    }
    if method != "GET" && method != "HEAD" {
        return response(405, Vec::new(), "text/plain", None, None);
    }
    let token = request.uri().path().trim_start_matches('/');
    if uuid::Uuid::parse_str(token).is_err() {
        return response(404, Vec::new(), "text/plain", None, None);
    }
    let Ok(media) = state.resolve_media(token) else {
        return response(404, Vec::new(), "text/plain", None, None);
    };
    let result = (|| -> Result<Response<Vec<u8>>, String> {
        let mut file = File::open(media.path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        if size > 100 * 1024 * 1024 {
            return Err("文件超过预览读取限制".into());
        }
        if media.mime == "image/svg+xml" {
            if size > 2 * 1024 * 1024 {
                return Err("SVG 超过读取限制".into());
            }
            let mut xml = String::new();
            file.read_to_string(&mut xml).map_err(|e| e.to_string())?;
            let bytes = sanitize_svg(&xml)?;
            return Ok(response(
                200,
                if method == "HEAD" {
                    vec![]
                } else {
                    bytes.clone()
                },
                media.mime,
                None,
                Some(bytes.len() as u64),
            ));
        }
        let range = request.headers().get("range").and_then(|h| h.to_str().ok());
        let (start, end, partial) = match parse_range(range, size) {
            Ok(r) => r,
            Err(_) => {
                return Ok(response(
                    416,
                    vec![],
                    media.mime,
                    Some(format!("bytes */{size}")),
                    None,
                ))
            }
        };
        let count = if size == 0 { 0 } else { end - start + 1 };
        let mut bytes = Vec::new();
        if method != "HEAD" {
            file.seek(SeekFrom::Start(start))
                .map_err(|e| e.to_string())?;
            file.take(count)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 != count {
                return Err("文件在预览期间发生变化".into());
            }
        }
        Ok(response(
            if partial { 206 } else { 200 },
            bytes,
            media.mime,
            partial.then(|| format!("bytes {start}-{end}/{size}")),
            Some(count),
        ))
    })();
    result.unwrap_or_else(|_| response(404, vec![], "text/plain", None, None))
}
fn response(
    status: u16,
    body: Vec<u8>,
    mime: &str,
    range: Option<String>,
    length: Option<u64>,
) -> Response<Vec<u8>> {
    let mut builder = Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")
        .header("Access-Control-Allow-Headers", "Range")
        .header(
            "Access-Control-Expose-Headers",
            "Content-Length, Content-Range, Accept-Ranges",
        )
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", "default-src 'none'; sandbox");
    if let Some(range) = range {
        builder = builder.header("Content-Range", range);
    }
    if let Some(length) = length {
        builder = builder.header("Content-Length", length.to_string());
    }
    builder
        .body(body)
        .expect("static preview headers are valid")
}
fn parse_range(range: Option<&str>, size: u64) -> Result<(u64, u64, bool), String> {
    let Some(range) = range else {
        return Ok((0, size.saturating_sub(1), false));
    };
    let range = range.strip_prefix("bytes=").ok_or("无效范围")?;
    if size == 0 || range.contains(',') {
        return Err("无效范围".into());
    }
    let (start, end) = range.split_once('-').ok_or("无效范围")?;
    let (start, end) = if start.is_empty() {
        let count = end.parse::<u64>().map_err(|_| "无效范围")?;
        if count == 0 {
            return Err("无效范围".into());
        }
        (size.saturating_sub(count), size - 1)
    } else {
        let start = start.parse::<u64>().map_err(|_| "无效范围")?;
        let end = if end.is_empty() {
            size - 1
        } else {
            end.parse::<u64>().map_err(|_| "无效范围")?.min(size - 1)
        };
        (start, end)
    };
    if start >= size || end < start {
        return Err("无效范围".into());
    }
    Ok((start, end, true))
}
fn sanitize_svg(xml: &str) -> Result<Vec<u8>, String> {
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new(Vec::new());
    let mut skipped = 0usize;
    let mut root = false;
    let tags = [
        "svg",
        "g",
        "path",
        "rect",
        "circle",
        "ellipse",
        "line",
        "polyline",
        "polygon",
        "text",
        "tspan",
        "defs",
        "linearGradient",
        "radialGradient",
        "stop",
        "clipPath",
        "mask",
        "title",
        "desc",
    ];
    let attrs = [
        "xmlns",
        "viewBox",
        "width",
        "height",
        "x",
        "y",
        "x1",
        "y1",
        "x2",
        "y2",
        "cx",
        "cy",
        "r",
        "rx",
        "ry",
        "d",
        "points",
        "fill",
        "stroke",
        "stroke-width",
        "opacity",
        "fill-opacity",
        "stroke-opacity",
        "transform",
        "id",
        "offset",
        "stop-color",
        "stop-opacity",
        "font-size",
        "text-anchor",
        "gradientUnits",
        "gradientTransform",
        "clip-path",
    ];
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) | Event::Empty(e) => {
                let is_empty = xml
                    .as_bytes()
                    .get(reader.buffer_position().saturating_sub(2) as usize)
                    == Some(&b'/');
                let name = std::str::from_utf8(e.name().as_ref())
                    .map_err(|e| e.to_string())?
                    .to_string();
                if skipped > 0 || !tags.contains(&name.as_str()) {
                    if !is_empty {
                        skipped += 1;
                    }
                    continue;
                }
                root |= name == "svg";
                let mut clean = BytesStart::new(name);
                let mut values = Vec::new();
                for a in e.attributes() {
                    let a = a.map_err(|e| e.to_string())?;
                    let key = std::str::from_utf8(a.key.as_ref())
                        .map_err(|e| e.to_string())?
                        .to_string();
                    let value = a.unescape_value().map_err(|e| e.to_string())?.into_owned();
                    if attrs.contains(&key.as_str())
                        && (!value.to_ascii_lowercase().contains("url(")
                            || value
                                .trim()
                                .strip_prefix("url(#")
                                .and_then(|v| v.strip_suffix(')'))
                                .is_some_and(|id| {
                                    !id.is_empty()
                                        && id.chars().all(|c| {
                                            c.is_ascii_alphanumeric() || c == '_' || c == '-'
                                        })
                                }))
                    {
                        values.push((key, value));
                    }
                }
                for (key, value) in &values {
                    clean.push_attribute((key.as_str(), value.as_str()));
                }
                writer
                    .write_event(if is_empty {
                        Event::Empty(clean)
                    } else {
                        Event::Start(clean)
                    })
                    .map_err(|e| e.to_string())?;
            }
            Event::End(e) => {
                if skipped > 0 {
                    skipped -= 1;
                } else {
                    writer
                        .write_event(Event::End(e))
                        .map_err(|e| e.to_string())?;
                }
            }
            Event::Text(e) if skipped == 0 => {
                writer
                    .write_event(Event::Text(e))
                    .map_err(|e| e.to_string())?;
            }
            Event::GeneralRef(e) if skipped == 0 => {
                writer
                    .write_event(Event::GeneralRef(e))
                    .map_err(|e| e.to_string())?;
            }
            Event::DocType(_) => return Err("SVG 不允许 DTD".into()),
            Event::Eof => break,
            _ => {}
        }
    }
    if !root {
        return Err("无效 SVG".into());
    }
    Ok(writer.into_inner())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_ranges() {
        assert_eq!(parse_range(Some("bytes=0-9"), 100).unwrap(), (0, 9, true));
        assert_eq!(parse_range(Some("bytes=-10"), 100).unwrap(), (90, 99, true));
        assert!(parse_range(Some("bytes=101-"), 100).is_err());
        assert!(parse_range(Some("bytes=0-1,5-9"), 100).is_err());
    }
    #[test]
    fn svg_removes_active_and_remote_content() {
        let output=String::from_utf8(sanitize_svg("<svg xmlns='http://www.w3.org/2000/svg' onload='x()'><script>alert(1)</script><image href='https://example.com/x'/><path d='M0 0' fill='red'/></svg>").unwrap()).unwrap();
        assert!(output.contains("path"));
        assert!(!output.contains("script"));
        assert!(!output.contains("onload"));
        assert!(!output.contains("example.com"));
    }
}
