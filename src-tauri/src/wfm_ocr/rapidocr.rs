use super::{powershell, Line, Page, Reply, CREATE_NO_WINDOW};
use serde_json::Value;
use std::{
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

static RAPIDOCR_ZIP: &[u8] = include_bytes!("../../assets/rapidocr_zh_v4.zip");
static INIT: Mutex<()> = Mutex::new(());
const EXE: &str = "RapidOCR-json.exe";
const MODELS: [(&str, &str); 4] = [
    ("det", "ch_PP-OCRv4_det_infer.onnx"),
    ("cls", "ch_ppocr_mobile_v2.0_cls_infer.onnx"),
    ("rec", "rec_ch_PP-OCRv4_infer.onnx"),
    ("keys", "dict_chinese.txt"),
];

fn nonempty(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn engine_dir() -> Result<PathBuf, String> {
    let dir = env::var_os("LOCALAPPDATA")
        .filter(|p| !p.is_empty())
        .map(|p| {
            PathBuf::from(p)
                .join("TennoBuildVault")
                .join("rapidocr_v020_zh_v4")
        })
        .unwrap_or_else(|| env::temp_dir().join("TennoBuildVault_rapidocr_v020_zh_v4"));
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    let marker = dir.join(".ready_v020");
    let models = dir.join("models");
    let complete =
        || nonempty(&dir.join(EXE)) && MODELS.iter().all(|(_, name)| nonempty(&models.join(name)));
    if nonempty(&marker) && complete() {
        return Ok(dir);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if marker.exists() {
        fs::remove_file(&marker).map_err(|e| e.to_string())?;
    }
    let mut zip = tempfile::Builder::new()
        .suffix(".zip")
        .tempfile_in(&dir)
        .map_err(|e| e.to_string())?;
    zip.write_all(RAPIDOCR_ZIP).map_err(|e| e.to_string())?;
    let zip = zip.into_temp_path();
    let output = powershell("$ErrorActionPreference='Stop'; Expand-Archive -LiteralPath $env:TV_ZIP -DestinationPath $env:TV_DST -Force")?
        .env("TV_ZIP", &zip).env("TV_DST", &dir).output().map_err(|e| e.to_string())?;
    if !output.status.success() || !complete() {
        return Err("RapidOCR extraction failed".into());
    }
    fs::write(marker, b"ready").map_err(|e| e.to_string())?;
    Ok(dir)
}

pub(super) fn run_ocr(path: &Path, bytes: &[u8]) -> Reply {
    let dir = engine_dir()?;
    // This build of RapidOCR can crash on non-ASCII command-line paths.
    // Keep the original file available for WinRT and scope any copy to this call.
    let staged;
    let image = if path.as_os_str().is_ascii() {
        path
    } else {
        let mut file = tempfile::Builder::new()
            .suffix(super::image_suffix(bytes))
            .tempfile_in(&dir)
            .map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        staged = file.into_temp_path();
        Path::new(staged.file_name().ok_or("Missing temporary image name")?)
    };
    let mut cmd = Command::new(dir.join(EXE));
    cmd.creation_flags(CREATE_NO_WINDOW)
        .current_dir(&dir)
        .arg("--models=models");
    for (key, name) in MODELS {
        cmd.arg(format!("--{key}={name}"));
    }
    let out = cmd
        .arg(format!("--image_path={}", image.display()))
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("RapidOCR exited with {}", out.status));
    }
    parse_rapidocr_stdout(&out.stdout, image_dimensions(bytes))
}

fn parse_rapidocr_stdout(stdout: &[u8], dimensions: Option<(u32, u32)>) -> Reply {
    let raw = stdout
        .split(|&b| b == b'\n')
        .rev()
        .map(<[u8]>::trim_ascii)
        .map(|s| s.strip_prefix(b"\xef\xbb\xbf").unwrap_or(s))
        .find(|s| s.starts_with(b"{") && s.ends_with(b"}"))
        .ok_or("Missing RapidOCR JSON")?;
    let result: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let rows = match result["code"].as_u64() {
        Some(100) => result["data"]
            .as_array()
            .ok_or("Missing OCR data")?
            .as_slice(),
        Some(101) => &[],
        _ => return Err("Unexpected RapidOCR code".into()),
    };
    let mut lines = Vec::new();
    let (mut width, mut height) = (1u32, 1u32);
    for row in rows {
        if row["score"].as_f64().ok_or("Missing score")? < 0.35 {
            continue;
        }
        let text = row["text"].as_str().ok_or("Missing text")?.to_owned();
        let points: [[f64; 2]; 4] =
            serde_json::from_value(row["box"].clone()).map_err(|e| e.to_string())?;
        let [mut x, mut y] = points[0];
        let (mut right, mut bottom) = (x, y);
        for [px, py] in points {
            x = x.min(px);
            y = y.min(py);
            right = right.max(px);
            bottom = bottom.max(py);
        }
        width = width.max(right.ceil() as u32);
        height = height.max(bottom.ceil() as u32);
        lines.push(Line {
            text,
            x,
            y,
            w: right - x,
            h: bottom - y,
        });
    }
    let (width, height) = dimensions.unwrap_or((width, height));
    serde_json::to_value(Page {
        width,
        height,
        lines,
    })
    .map_err(|e| e.to_string())
}

fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let (w, h) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16)? == b"IHDR" {
        (
            u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?),
            u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?),
        )
    } else if bytes.starts_with(b"BM") {
        let w = i32::from_le_bytes(bytes.get(18..22)?.try_into().ok()?);
        let h = i32::from_le_bytes(bytes.get(22..26)?.try_into().ok()?);
        (w.try_into().ok()?, h.unsigned_abs())
    } else {
        jpeg_dimensions(bytes.strip_prefix(b"\xff\xd8")?)?
    };
    (w > 0 && h > 0).then_some((w, h))
}

fn jpeg_dimensions(mut bytes: &[u8]) -> Option<(u32, u32)> {
    loop {
        bytes = bytes.strip_prefix(&[0xff])?;
        while bytes.first() == Some(&0xff) {
            bytes = &bytes[1..];
        }
        let (&marker, rest) = bytes.split_first()?;
        match marker {
            0xda | 0xd9 => return None,
            0x01 | 0xd0..=0xd8 => {
                bytes = rest;
                continue;
            }
            _ => {}
        }
        let len = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?) as usize;
        let segment = rest.get(2..len)?;
        if matches!(marker, 0xc0..=0xc2) {
            let [_, yh, yl, xh, xl, ..] = *segment else {
                return None;
            };
            return Some((
                u16::from_be_bytes([xh, xl]).into(),
                u16::from_be_bytes([yh, yl]).into(),
            ));
        }
        bytes = &rest[len..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn polygon_and_threshold() {
        let output = "loading\r\n{\"code\":100,\"data\":[{\"text\":\"中文\",\"score\":0.35,\"box\":[[4,3],[12.5,1],[15,8],[1,10]]},{\"score\":0.349,\"text\":\"noise\",\"box\":[[0,0],[1,0],[1,1],[0,1]]}]}\r\ndone";
        let page = parse_rapidocr_stdout(output.as_bytes(), None).unwrap();
        assert_eq!(
            page,
            json!({"width":15,"height":10,"lines":[{"text":"中文","x":1.0,"y":1.0,"w":14.0,"h":9.0}]})
        );
    }

    #[test]
    fn no_text() {
        let raw = br#"{"code":101,"data":"No text found in image."}"#;
        assert_eq!(
            parse_rapidocr_stdout(raw, Some((800, 600))).unwrap(),
            json!({"width":800,"height":600,"lines":[]})
        );
        assert_eq!(
            parse_rapidocr_stdout(raw, None).unwrap(),
            json!({"width":1,"height":1,"lines":[]})
        );
    }

    #[test]
    fn invalid_output() {
        for raw in [
            "error",
            "{bad}",
            r#"{"code":500}"#,
            r#"{"code":100}"#,
            r#"{"code":100,"data":[{"score":1,"text":"x","box":[[1,2]]}]}"#,
        ] {
            assert!(parse_rapidocr_stdout(raw.as_bytes(), None).is_err());
        }
    }

    #[test]
    fn png_ihdr() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x03\x20\0\0\x02\x58";
        assert_eq!(image_dimensions(png), Some((800, 600)));
        assert_eq!(image_dimensions(&png[..23]), None);
    }

    #[test]
    fn jpeg_sof() {
        for marker in 0xc0..=0xc2 {
            let mut data =
                *b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x0b\x08\x02\x58\x03\x20\x01\x01\x11\0";
            data[9] = marker;
            assert_eq!(image_dimensions(&data), Some((800, 600)));
            for end in 0..data.len() {
                assert_eq!(image_dimensions(&data[..end]), None);
            }
        }
        assert_eq!(image_dimensions(b"\xff\xd8\xff\xe0\0\x01"), None);
    }

    #[test]
    fn bmp_dimensions() {
        let mut bmp = [0; 26];
        bmp[..2].copy_from_slice(b"BM");
        bmp[18..22].copy_from_slice(&800i32.to_le_bytes());
        for height in [600i32, -600] {
            bmp[22..26].copy_from_slice(&height.to_le_bytes());
            assert_eq!(image_dimensions(&bmp), Some((800, 600)));
        }
    }
}
