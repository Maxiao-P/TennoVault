use super::*;

#[test]
fn slugs() {
    assert!(valid_slug("frost_prime_set"));
    assert!(valid_slug(&"9".repeat(120)));
    for bad in [
        "",
        "A",
        "..",
        "a/b",
        "a%2f",
        "a?b",
        "雪",
        "a\n",
        &"a".repeat(121),
    ] {
        assert!(!valid_slug(bad));
    }
}

#[test]
fn top_five() {
    let rows:Vec<_>=(0..9).rev().map(|p|json!({"platinum":p,"quantity":2,"visible":p!=0,"user":{"ingameName":"test","status":"online"}})).collect();
    let data = orders(&json!({"data":{"sell":rows,"buy":rows}})).unwrap();
    for (k, expected) in [("sell", [1, 2, 3, 4, 5]), ("buy", [8, 7, 6, 5, 4])] {
        let list = data[k].as_array().unwrap();
        assert_eq!(
            list.iter()
                .map(|v| v["platinum"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(list[0]["user"], "test");
    }
    assert!(orders(&json!({})).is_err());
}

#[test]
fn compact() {
    let row = json!({"slug":"frost_prime_set","tags":["prime","set"],"i18n":{"zh-hans":{"name":"冰雪"},"en":{"name":"Frost"}},"ducats":175});
    assert_eq!(
        item(&row).unwrap(),
        json!(["frost_prime_set", "冰雪", "Frost", 175, "PS"])
    );
}

#[test]
fn page_and_image() {
    let page =
        json!({"width":800,"height":420,"lines":[{"text":"测试","x":1.5,"y":2,"w":12,"h":10}]});
    let result = parse_page(page.to_string().as_bytes()).unwrap();
    assert_eq!(result["lines"][0]["x"], 1.5);
    assert_eq!(result["lines"][0]["text"], "测试");
    assert!(parse_page(br#"{"width":1,"height":1,"lines":[{}]}"#).is_err());
    assert_eq!(
        image_data("data:image/png;base64,YQ==").unwrap(),
        image_data("YQ==").unwrap()
    );
    assert!(image_data("!!!!").is_err());
}

#[test]
fn consume_once_and_expire() {
    let state = PendingOcrState::default();
    *state.0.lock().unwrap() = Some((Instant::now(), Err("capture".into())));
    assert!(state.take().unwrap().is_err());
    assert!(state.take().is_none());
    *state.0.lock().unwrap() = Some((Instant::now() - Duration::from_secs(8), Ok(Value::Null)));
    assert!(state.take().is_none());
}

#[test]
#[ignore = "requires Windows OCR language pack"]
fn live_ocr() {
    let img=Command::new("powershell.exe").creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",r#"
    Add-Type -AssemblyName System.Drawing
    $b=[Drawing.Bitmap]::new(800,180)
    $g=[Drawing.Graphics]::FromImage($b)
    $g.Clear([Drawing.Color]::White)
    $g.DrawString('FROST PRIME 12345',[Drawing.Font]::new('Arial',42),[Drawing.Brushes]::Black,20,40)
    $s=[IO.MemoryStream]::new()
    $b.Save($s,[Drawing.Imaging.ImageFormat]::Png)
    [Console]::Write([Convert]::ToBase64String($s.ToArray()))
    "#]).output().unwrap();
    assert!(img.status.success());
    let result =
        tauri::async_runtime::block_on(ocr_image_base64(String::from_utf8(img.stdout).unwrap()))
            .unwrap();
    println!("{result}");
    assert_eq!(result["width"], 800);
    assert!(result["lines"].as_array().unwrap().iter().any(|l| l["text"]
        .as_str()
        .unwrap()
        .replace(' ', "")
        .contains("12345")
        && l["w"].as_f64().unwrap() > 0.));
}

#[test]
#[ignore = "requires WFM network access"]
fn live_wfm() {
    tauri::async_runtime::block_on(async {
        let result = wfm_fetch_top_orders("frost_prime_set".into())
            .await
            .unwrap();
        for k in ["sell", "buy"] {
            let rows = result[k].as_array().unwrap();
            println!("{k}: {} rows, top {}", rows.len(), result[k][0]["platinum"]);
            assert!((1..=5).contains(&rows.len()));
        }
        let items = wfm_fetch_items().await.unwrap();
        let rows = items.as_array().unwrap();
        let frost = rows.iter().find(|v| v[0] == "frost_prime_set").unwrap();
        println!("{} items, {frost}", rows.len());
        assert_eq!(frost[4], "PS");
    });
}
